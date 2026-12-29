//! The sidebar's projects: the user's projects first (from the shared store, the GPUI app's too),
//! each owning the sessions whose folder lies in one of its folders; then one automatic project
//! per git repository the other sessions ran in; and a "Home" bucket, first, for the rest. A
//! repository shows as one lane (not split by branch or worktree: neither is recorded
//! per session). Typed over any session row ([`TreeRow`]).
//!
//! Diverged (native CP8.3): [`tree_with`] takes a [`Placement`]: a session put in
//! a project by choice (`projects.json`, [`crate::project_data`]) goes there, and threads working
//! in their own scratch folder (`<data>/scratch/<id>`) share one "No folder" lane instead of each
//! making a repository. A project may have no folder at all. With an empty `Placement` the
//! grouping is by folder only.
//!
//! Removing a project (CP11.8, [`crate::Core::remove_project`]) archives its threads and then
//! keeps them out of every folder's project (`projects.json`, `kept_out`): deleting the row
//! alone left the threads pointing at a folder in a git repository, and `tree_with` built an
//! automatic project of the same name from them. No thread is ever deleted. An automatic project
//! is removed the same way; it has no row, so only its threads are touched.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::Context as _;
use athena_store::{Project, SessionRecord, project_for_path};

/// The synthetic bucket for sessions no project claims.
pub const NO_PROJECT_ID: &str = "__no_project__";
/// Its label.
pub const NO_PROJECT_LABEL: &str = "Home";
/// The lane a repository's sessions sit in (`DEFAULT_BRANCH_LABEL`).
pub const LANE_LABEL: &str = "main";

/// What the tree needs of a session row.
pub trait TreeRow {
    /// The session's folder.
    fn cwd(&self) -> &str;
    /// When it was last active (seconds), if known.
    fn last_active(&self) -> Option<f64>;
    /// The session's id (membership in `projects.json` is by id); empty when unknown.
    fn id(&self) -> &str {
        ""
    }
}

/// What places a session besides its folder (CP8.3, `project_data.rs`).
#[derive(Debug, Default, Clone, Copy)]
pub struct Placement<'p> {
    /// Session id → the project the user put it in. It wins over the session's folder while that
    /// project exists (a stale entry is ignored).
    pub members: Option<&'p HashMap<String, String>>,
    /// The data folder's `scratch` folder: a session working in its own scratch folder has no
    /// folder of its own, so it never makes a repository (the data folder may sit in one).
    pub scratch: Option<&'p str>,
    /// The threads of removed projects (CP11.8): unless a project has them by choice, no folder
    /// claims them and they sit in the Home bucket.
    pub kept_out: Option<&'p HashSet<String>>,
}

/// The label of the lane a project's folderless sessions sit in.
pub const NO_FOLDER_LABEL: &str = "No folder";

impl Placement<'_> {
    /// Whether session `id` is kept out of any folder's project.
    fn is_kept_out(&self, id: &str) -> bool {
        self.kept_out.is_some_and(|kept| kept.contains(id))
    }

    /// Whether `cwd` lies in the scratch folder (a session's own scratch folder).
    pub fn is_scratch(&self, cwd: &str) -> bool {
        self.scratch.is_some_and(|root| {
            let (root, cwd) = (path_key(root), path_key(cwd));
            cwd.len() > root.len() && cwd.starts_with(&root) && cwd.as_bytes()[root.len()] == b'/'
        })
    }
}

/// A folder's last part (`C:\work\mine` → `mine`).
pub fn base_name(path: &str) -> String {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_string()
}

/// A path's identity for grouping: its segments, split on either slash,
/// case-folded, without a trailing slash. Windows spells one folder `C:\a\b`, `C:/a/b` or
/// `c:\a\b\` depending on who recorded it (the folder dialog, the page, a terminal); compared as
/// text they were different folders, and a project showed its folder twice.
pub fn path_key(path: &str) -> String {
    path.split(['/', '\\'])
        .filter(|segment| !segment.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join("/")
}

/// The folders a thread's Files tab may show (CP11.15), and which one it starts on. Built from the
/// store ([`crate::Core::thread_folders`], which decides) and from the list on screen (the native
/// panel, which asks), by this one rule.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreadFolders {
    /// The project's folders, the primary first, then the thread's own folder when it is none of
    /// them ([`Self::apart`]).
    pub list: Vec<String>,
    /// The folder the agent works in.
    pub own: String,
    /// The thread's own folder is not one of the project's: a worktree, a folder inside one of
    /// them, a scratch folder, a folder since taken out of the project.
    pub apart: bool,
}

impl ThreadFolders {
    pub fn new(project: &[String], own: &str) -> Self {
        let mut list = project.to_vec();
        let apart = !own.trim().is_empty() && !list.iter().any(|f| path_key(f) == path_key(own));
        if apart {
            list.push(own.to_string());
        }
        Self {
            list,
            own: own.to_string(),
            apart,
        }
    }

    /// The folder shown until another is chosen: the primary one, or the thread's own when that is
    /// not one of the project's (the primary folder would be another copy of the files, or a
    /// folder above them, and not what the agent works on).
    pub fn start(&self) -> Option<&str> {
        if self.apart {
            self.list.last()
        } else {
            self.list.first()
        }
        .map(String::as_str)
    }

    /// The one of the folders that `asked` spells (case and slashes aside).
    pub fn find(&self, asked: &str) -> Option<&str> {
        self.list
            .iter()
            .find(|f| path_key(f) == path_key(asked))
            .map(String::as_str)
    }

    /// The folder to show: the chosen one while it is still in the list, else [`Self::start`].
    pub fn shown(&self, chosen: Option<&str>) -> Option<&str> {
        chosen
            .and_then(|chosen| self.find(chosen))
            .or_else(|| self.start())
    }
}

/// The git repository a folder is in (the nearest folder holding `.git`), if any. A network path
/// (`\\server\share`, `//server`) is not looked into: this runs on every sidebar refresh, and each
/// look would contact the server with the user's credentials (CP8.3 review).
pub fn git_root(cwd: &str) -> Option<String> {
    let lexical_share = (cwd.starts_with(r"\\") || cwd.starts_with("//"))
        && !cwd
            .strip_prefix(r"\\?\")
            .is_some_and(|rest| rest.as_bytes().get(1) == Some(&b':'));
    if lexical_share {
        return None;
    }
    Path::new(cwd)
        .ancestors()
        .find(|dir| dir.join(".git").exists())
        .map(|root| root.display().to_string())
}

/// Newest first, keeping the given order among equals.
fn newest_first<R: TreeRow>(rows: &mut [&R]) {
    rows.sort_by(|a, b| {
        b.last_active()
            .partial_cmp(&a.last_active())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
}

/// What a repository entry under a project is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepoKind {
    /// A folder sessions ran in, with its one lane (`is_git`: a git repository's root).
    Lane { is_git: bool },
    /// A folder the project declares that no session ran in (an empty project still shows it).
    Folder,
    /// The Home bucket's one lane.
    Home,
}

/// A repository (or folder) under a project.
#[derive(Debug)]
pub struct Repo<'a, R> {
    /// Its folder; `None` for Home.
    pub root: Option<String>,
    pub label: String,
    pub kind: RepoKind,
    /// Its sessions, newest first.
    pub sessions: Vec<&'a R>,
}

/// What a project node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    /// One of the user's projects.
    Project,
    /// A repository sessions ran in that no project claims.
    Auto,
    /// The Home bucket.
    NoProject,
}

/// A project in the tree.
#[derive(Debug)]
pub struct Node<'a, R> {
    pub id: String,
    pub label: String,
    pub path: Option<String>,
    pub kind: NodeKind,
    pub repos: Vec<Repo<'a, R>>,
    /// Its sessions, in the order the rows came.
    pub sessions: Vec<&'a R>,
}

impl<R: TreeRow> Node<'_, R> {
    /// The newest activity among its sessions (0 without any).
    pub fn last_active(&self) -> f64 {
        self.sessions
            .iter()
            .filter_map(|s| s.last_active())
            .fold(0.0, f64::max)
    }

    /// Its newest `limit` sessions.
    pub fn previews(&self, limit: usize) -> Vec<&R> {
        let mut previews = self.sessions.clone();
        newest_first(&mut previews);
        previews.truncate(limit);
        previews
    }
}

/// The tree, and every session it placed (in the order the nodes list them).
#[derive(Debug)]
pub struct Tree<'a, R> {
    pub nodes: Vec<Node<'a, R>>,
    pub scoped: Vec<&'a R>,
}

/// `repo → lane → sessions` for one project's sessions, plus a repo for each declared folder no
/// session covers.
fn repos<'a, R: TreeRow>(
    sessions: &[&'a R],
    folders: &[String],
    roots: &mut HashMap<String, Option<String>>,
    placement: &Placement<'_>,
) -> Vec<Repo<'a, R>> {
    let mut order: Vec<String> = Vec::new();
    let mut by_root: HashMap<String, (bool, Vec<&'a R>)> = HashMap::new();
    for session in sessions {
        let cwd = session.cwd().to_string();
        // Folderless sessions share one lane, under the scratch folder.
        let (root, is_git) = match placement.scratch.filter(|_| placement.is_scratch(&cwd)) {
            Some(scratch) => (scratch.to_string(), false),
            None => {
                let git = roots
                    .entry(cwd.clone())
                    .or_insert_with(|| git_root(&cwd))
                    .clone();
                match git {
                    Some(root) => (root, true),
                    None => (cwd, false),
                }
            }
        };
        let key = path_key(&root);
        if !by_root.contains_key(&key) {
            order.push(root.clone());
        }
        by_root
            .entry(key)
            .or_insert((is_git, Vec::new()))
            .1
            .push(*session);
    }
    let mut out: Vec<Repo<'a, R>> = order
        .iter()
        .map(|root| {
            let (is_git, rows) = &by_root[&path_key(root)];
            let mut rows = rows.clone();
            newest_first(&mut rows);
            let scratch = placement
                .scratch
                .is_some_and(|s| path_key(s) == path_key(root));
            Repo {
                root: Some(root.clone()),
                label: if scratch {
                    NO_FOLDER_LABEL.to_string()
                } else {
                    base_name(root)
                },
                kind: RepoKind::Lane { is_git: *is_git },
                sessions: rows,
            }
        })
        .collect();
    for folder in folders {
        let root =
            git_root(folder).unwrap_or_else(|| folder.trim_end_matches(['/', '\\']).to_string());
        if !out.iter().any(|repo| {
            repo.root
                .as_deref()
                .is_some_and(|id| path_key(id) == path_key(&root))
        }) {
            out.push(Repo {
                label: base_name(&root),
                root: Some(root),
                kind: RepoKind::Folder,
                sessions: Vec::new(),
            });
        }
    }
    out
}

/// The tree (`build_tree`) over the sessions' rows, placed by their folders alone.
pub fn tree<'a, R: TreeRow>(projects: &[Project], sessions: &'a [R]) -> Tree<'a, R> {
    tree_with(projects, sessions, &Placement::default())
}

/// The tree, with the sessions the user put in a project placed there (`projects.json`) and the
/// folderless sessions kept out of any repository.
pub fn tree_with<'a, R: TreeRow>(
    projects: &[Project],
    sessions: &'a [R],
    placement: &Placement<'_>,
) -> Tree<'a, R> {
    let mut roots: HashMap<String, Option<String>> = HashMap::new();
    let mut owned: HashMap<&str, Vec<&'a R>> = HashMap::new();
    let mut unowned: Vec<&'a R> = Vec::new();
    for session in sessions {
        let chosen = placement
            .members
            .and_then(|members| members.get(session.id()))
            .and_then(|id| projects.iter().find(|p| &p.id == id));
        let by_folder = || {
            (!placement.is_kept_out(session.id()))
                .then(|| project_for_path(projects, session.cwd()))
                .flatten()
        };
        match chosen.or_else(by_folder) {
            Some(project) => owned.entry(project.id.as_str()).or_default().push(session),
            None => unowned.push(session),
        }
    }
    let mut nodes = Vec::new();
    let mut scoped: Vec<&'a R> = Vec::new();
    // The user's projects, shown even without sessions.
    for project in projects {
        let rows = owned.remove(project.id.as_str()).unwrap_or_default();
        scoped.extend(rows.iter().copied());
        nodes.push(Node {
            id: project.id.clone(),
            label: project.name.clone(),
            path: project.primary_folder().map(str::to_string),
            kind: NodeKind::Project,
            repos: repos(&rows, &project.folders, &mut roots, placement),
            sessions: rows,
        });
    }
    // Automatic projects: the git repositories the other sessions ran in.
    let mut auto_order: Vec<String> = Vec::new();
    let mut auto: HashMap<String, Vec<&'a R>> = HashMap::new();
    let mut homeless: Vec<&'a R> = Vec::new();
    for session in unowned {
        let cwd = session.cwd().to_string();
        if placement.is_scratch(&cwd) || placement.is_kept_out(session.id()) {
            homeless.push(session);
            continue;
        }
        match roots
            .entry(cwd.clone())
            .or_insert_with(|| git_root(&cwd))
            .clone()
        {
            Some(root) => {
                // One project per folder however it's spelled; shown as first seen.
                let key = path_key(&root);
                if !auto.contains_key(&key) {
                    auto_order.push(root.clone());
                }
                auto.entry(key).or_default().push(session);
            }
            None => homeless.push(session),
        }
    }
    for root in auto_order {
        let rows = auto[&path_key(&root)].clone();
        scoped.extend(rows.iter().copied());
        nodes.push(Node {
            id: root.clone(),
            label: base_name(&root),
            path: Some(root),
            kind: NodeKind::Auto,
            repos: repos(&rows, &[], &mut roots, placement),
            sessions: rows,
        });
    }
    // Home leads the list when anything is left for it.
    if !homeless.is_empty() {
        scoped.extend(homeless.iter().copied());
        let mut lane = homeless.clone();
        newest_first(&mut lane);
        nodes.insert(
            0,
            Node {
                id: NO_PROJECT_ID.to_string(),
                label: NO_PROJECT_LABEL.to_string(),
                path: None,
                kind: NodeKind::NoProject,
                repos: vec![Repo {
                    root: None,
                    label: NO_PROJECT_LABEL.to_string(),
                    kind: RepoKind::Home,
                    sessions: lane,
                }],
                sessions: homeless,
            },
        );
    }
    Tree { nodes, scoped }
}

/// What [`crate::Core::project_removal`] found: what Remove project's question says, and why it
/// waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRemoval {
    /// The threads Remove archives (those not in the archive already).
    pub threads: usize,
    /// Why it cannot be removed now: a thread runs, has background work, or `projects.json`
    /// cannot be written.
    pub blocked: Option<String>,
}

/// A project [`crate::Core::remove_project`] removed: what [`crate::Core::restore_project`]
/// puts back (CP12.13). It is held in memory only, for as long as the app offers "Undo".
#[derive(Debug, Clone)]
pub struct RemovedProject {
    /// The id the removal was asked with.
    pub id: String,
    /// The stored row (`None` for an automatic project, which has none).
    row: Option<Project>,
    /// What `projects.json` and `project-icons/` held for it.
    data: Option<crate::project_data::ProjectBackup>,
    /// The threads the removal archived, each with whether it was pinned.
    archived: Vec<(String, bool)>,
    /// The threads the removal kept out of any folder's project.
    kept_out: Vec<String>,
}

/// A stored session as a tree row.
struct Stored(SessionRecord);

impl TreeRow for Stored {
    fn cwd(&self) -> &str {
        &self.0.cwd
    }

    fn last_active(&self) -> Option<f64> {
        Some(self.0.updated_at as f64)
    }

    fn id(&self) -> &str {
        &self.0.id
    }
}

/// A thread's name in a message: its title, else what the sidebar calls an untitled one.
pub(crate) fn thread_title(session: &SessionRecord) -> String {
    let title = session.title.as_deref().unwrap_or_default();
    let title = title
        .split(char::is_control)
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if title.is_empty() {
        "New thread".to_string()
    } else {
        title
    }
}

/// A project's edit (`projects.update`, `projects.add_folder`): a new name, and a folder added
/// (first when it becomes the primary one; moved there if it was already listed).
#[derive(Debug, Default)]
pub struct ProjectEdit {
    pub name: Option<String>,
    pub folder: Option<String>,
    pub primary: bool,
}

impl crate::Core {
    /// The user's projects (the shared store's, the GPUI app's too). Blocking.
    pub fn projects(&self) -> Vec<Project> {
        self.runtime.store().list_projects().unwrap_or_default()
    }

    /// Makes a project of these folders, `primary` first. Blocking.
    pub fn create_project(
        &self,
        name: &str,
        mut folders: Vec<String>,
        primary: Option<String>,
    ) -> anyhow::Result<Project> {
        if let Some(primary) = primary.filter(|p| !p.is_empty()) {
            folders.retain(|f| f != &primary);
            folders.insert(0, primary);
        }
        self.runtime.store().create_project(name, &folders)
    }

    /// Edits a project; `Ok(None)` when there is no such project. Blocking.
    pub fn update_project(&self, id: &str, edit: ProjectEdit) -> anyhow::Result<Option<Project>> {
        let Some(mut project) = self.projects().into_iter().find(|p| p.id == id) else {
            return Ok(None);
        };
        if let Some(name) = edit.name.as_deref() {
            project.name = name.trim().to_string();
        }
        if let Some(path) = edit.folder {
            project.folders.retain(|f| f != &path);
            if edit.primary {
                project.folders.insert(0, path);
            } else {
                project.folders.push(path);
            }
        }
        self.runtime
            .store()
            .update_project(&project.id, &project.name, &project.folders)?;
        Ok(Some(project))
    }

    /// What removing project `id` (a project of the user's, or an automatic one's folder) would
    /// do: how many threads it archives, and why it has to wait. Blocking.
    pub fn project_removal(&self, id: &str) -> anyhow::Result<ProjectRemoval> {
        if let Some(why) = self.project_data.broken() {
            return Ok(ProjectRemoval {
                threads: 0,
                blocked: Some(why),
            });
        }
        let (_, sessions) = self.project_threads(id)?;
        Ok(ProjectRemoval {
            threads: sessions
                .iter()
                .filter(|s| !self.archive.is_archived(&s.id))
                .count(),
            blocked: self.removal_blocker(&sessions),
        })
    }

    /// Removes a project: archives its threads, keeps them out of any folder's project (so
    /// nothing rebuilds it, and a restored one sits under No project), then deletes the row,
    /// icon and members (an automatic project has none). Refused while one of its threads runs or
    /// has background work. No thread is deleted and nothing on disk outside the data folder is
    /// touched. A thread that cannot be archived is named and the project stays; whatever step
    /// fails, the threads archived before it come back, pins too. What it answers undoes it
    /// ([`Core::restore_project`]). Blocking.
    pub fn remove_project(&self, id: &str) -> anyhow::Result<RemovedProject> {
        if let Some(why) = self.project_data.broken() {
            anyhow::bail!(why);
        }
        let (kind, sessions) = self.project_threads(id)?;
        if let Some(why) = self.removal_blocker(&sessions) {
            anyhow::bail!(why);
        }
        // Read before anything changes, so a read that fails leaves all as it was: an undo puts
        // back exactly this.
        let row = match kind {
            NodeKind::Project => self
                .runtime
                .store()
                .list_projects()?
                .into_iter()
                .find(|project| project.id == id),
            _ => None,
        };
        let data = row.as_ref().map(|_| self.project_data.backup(id));
        let kept_before = self.project_data.kept_out();
        let mut archived: Vec<&SessionRecord> = Vec::new();
        for session in &sessions {
            match self.archive_for_removal(session) {
                Ok(true) => archived.push(session),
                Ok(false) => {}
                Err(e) => {
                    self.unarchive_after_removal(&archived);
                    return Err(e.context(format!(
                        "Could not archive \"{}\", so the project was not removed",
                        thread_title(session)
                    )));
                }
            }
        }
        let ids: Vec<String> = sessions.iter().map(|s| s.id.clone()).collect();
        let removed = RemovedProject {
            id: id.to_string(),
            row,
            data,
            archived: archived.iter().map(|s| (s.id.clone(), s.pinned)).collect(),
            kept_out: ids
                .iter()
                .filter(|sid| !kept_before.contains(*sid))
                .cloned()
                .collect(),
        };
        if let Err(e) = self.project_data.keep_out(&ids) {
            self.unarchive_after_removal(&archived);
            return Err(e.context("The project was not removed"));
        }
        if kind == NodeKind::Project {
            if let Err(e) = self.runtime.store().delete_project(id) {
                // It is still there: its threads go on belonging to it by their folder.
                if let Err(undo) = self.project_data.let_in(&ids) {
                    tracing::warn!("letting {id}'s threads back in: {undo:#}");
                }
                self.unarchive_after_removal(&archived);
                return Err(e.context("The project was not removed"));
            }
            if let Err(e) = self.project_data.forget_project(id) {
                tracing::warn!("removing project {id} from projects.json: {e:#}");
            }
        }
        Ok(removed)
    }

    /// Undoes [`Core::remove_project`] (CP12.13): the project's row under its old id, its icon
    /// and members, and the threads the removal archived, pins too. What the user changed since
    /// stays as they made it: a thread moved to another project, or taken out of the archive by
    /// hand. Blocking.
    pub fn restore_project(&self, removed: &RemovedProject) -> anyhow::Result<()> {
        if let Some(why) = self.project_data.broken() {
            anyhow::bail!(why);
        }
        if let Some(row) = &removed.row {
            let store = self.runtime.store();
            if !store.list_projects()?.iter().any(|p| p.id == row.id) {
                store.restore_project(row)?;
            }
        }
        if let Some(data) = &removed.data {
            self.project_data.restore(&removed.id, data)?;
        }
        self.project_data.let_in(&removed.kept_out)?;
        let now = chrono::Utc::now().timestamp_millis();
        let store = self.runtime.store();
        for (id, pinned) in &removed.archived {
            self.archive.set(id, false, now);
            if *pinned && store.session(id)?.is_some() {
                store.set_pinned(id, true)?;
            }
        }
        Ok(())
    }

    /// The project `id` with every stored thread the sidebar places in it, the archived ones
    /// too (all of them must be kept out, or a restore would rebuild the project).
    fn project_threads(&self, id: &str) -> anyhow::Result<(NodeKind, Vec<SessionRecord>)> {
        let store = self.runtime.store();
        let projects = store.list_projects()?;
        let rows: Vec<Stored> = store
            .list_sessions(100_000)?
            .into_iter()
            .map(Stored)
            .collect();
        let members = self.project_data.members();
        let kept_out = self.project_data.kept_out();
        let scratch = self.scratch_root();
        let placement = Placement {
            members: Some(&members),
            scratch: Some(&scratch),
            kept_out: Some(&kept_out),
        };
        let tree = tree_with(&projects, &rows, &placement);
        let node = tree
            .nodes
            .iter()
            .find(|node| match node.kind {
                NodeKind::Project => node.id == id,
                NodeKind::Auto => path_key(&node.id) == path_key(id),
                NodeKind::NoProject => false,
            })
            .context("That project no longer exists.")?;
        Ok((
            node.kind,
            node.sessions.iter().map(|row| row.0.clone()).collect(),
        ))
    }

    /// Why a project holding `sessions` cannot be removed yet.
    fn removal_blocker(&self, sessions: &[SessionRecord]) -> Option<String> {
        let running = |s: &&SessionRecord| self.is_live(&s.id) || self.runtime.is_running(&s.id);
        if let Some(session) = sessions.iter().find(running) {
            return Some(format!(
                "\"{}\" is running. Stop it, then remove the project.",
                thread_title(session)
            ));
        }
        sessions.iter().find_map(|session| {
            let title = thread_title(session);
            if self
                .processes(&session.id)
                .iter()
                .any(|p| p["status"] == "running")
            {
                Some(format!(
                    "\"{title}\" has a background process running. Ask it to stop the process, \
                     then remove the project."
                ))
            } else if !self.subagents(&session.id).is_empty() {
                Some(format!(
                    "\"{title}\" has a subagent running. Stop it, then remove the project."
                ))
            } else {
                None
            }
        })
    }

    /// Archives one thread of a project being removed. One already in the archive is left as it
    /// is (`false`; one the idle sweep hid still comes back when used); a pinned one is unpinned; a
    /// write that fails is an error and changes nothing about the thread.
    fn archive_for_removal(&self, session: &SessionRecord) -> anyhow::Result<bool> {
        if self.archive.is_archived(&session.id) {
            return Ok(false);
        }
        let store = self.runtime.store();
        if session.pinned {
            store.set_pinned(&session.id, false)?;
        }
        let now = chrono::Utc::now().timestamp_millis();
        let archived = self.archive.try_archive(&session.id, now);
        if archived.is_err() {
            self.pin_again(session);
        }
        archived
    }

    /// Brings back the threads a removal archived before it failed.
    fn unarchive_after_removal(&self, archived: &[&SessionRecord]) {
        let now = chrono::Utc::now().timestamp_millis();
        for session in archived {
            self.archive.set(&session.id, false, now);
            self.pin_again(session);
        }
    }

    /// Pins a thread again that was pinned before its project's removal failed.
    fn pin_again(&self, session: &SessionRecord) {
        if session.pinned
            && let Err(e) = self.runtime.store().set_pinned(&session.id, true)
        {
            tracing::warn!("pinning {} again: {e:#}", session.id);
        }
    }

    /// Sets a project's name and its folders, in order (the first is the primary one; none is
    /// allowed: a project is a container that holds its threads without a folder). A folder
    /// listed twice, however spelled, is kept once. Sessions keep the folder they work in.
    /// `Ok(None)` when there is no such project. Blocking.
    pub fn set_project(
        &self,
        id: &str,
        name: &str,
        folders: Vec<String>,
    ) -> anyhow::Result<Option<Project>> {
        let Some(mut project) = self.projects().into_iter().find(|p| p.id == id) else {
            return Ok(None);
        };
        let name = name.trim();
        if !name.is_empty() {
            project.name = name.to_string();
        }
        // A network folder is refused: every sidebar refresh would look into it (`git_root`),
        // and Windows hands the user's credentials to whatever server it names. (One the project
        // already had, from before, is kept: the edit must still save its name.)
        let had: std::collections::HashSet<String> =
            project.folders.iter().map(|f| path_key(f)).collect();
        if let Some(remote) = folders.iter().find(|f| {
            !f.trim().is_empty()
                && !had.contains(&path_key(f))
                && !crate::project_data::is_local_path(Path::new(f.trim()))
        }) {
            anyhow::bail!(
                "{} is not a folder on this computer; network folders can't be added.",
                remote.trim()
            );
        }
        let mut seen = std::collections::HashSet::new();
        project.folders = folders
            .into_iter()
            .map(|f| f.trim().to_string())
            .filter(|f| !f.is_empty() && seen.insert(path_key(f)))
            .collect();
        self.runtime
            .store()
            .update_project(&project.id, &project.name, &project.folders)?;
        Ok(Some(project))
    }

    /// Each project's icon (`projects.json`). Blocking.
    pub fn project_icons(&self) -> HashMap<String, crate::project_data::ProjectIcon> {
        self.project_data.icons()
    }

    /// Sets a project's icon; a picture is checked and copied into the data folder. Blocking.
    pub fn set_project_icon(
        &self,
        id: &str,
        choice: crate::project_data::IconChoice,
    ) -> anyhow::Result<()> {
        self.project_data.set_icon(id, choice)
    }

    /// Session id → the project the user put it in (`projects.json`). Blocking.
    pub fn project_members(&self) -> HashMap<String, String> {
        self.project_data.members()
    }

    /// The threads kept out of any folder's project (their project was removed). Blocking.
    pub fn kept_out_sessions(&self) -> HashSet<String> {
        self.project_data.kept_out()
    }

    /// The folders the `@` menu searches for thread `session`: its own folder first, then the
    /// other folders of the project it belongs to (the one it was put in by choice, else the one
    /// holding its folder; `Project::other_folders`). Empty for a thread that is gone. Blocking.
    pub fn mention_folders_of_thread(&self, session: &str) -> Vec<PathBuf> {
        let Ok(Some(record)) = self.runtime.store().session(session) else {
            return Vec::new();
        };
        let projects = self.projects();
        let chosen = self
            .project_data
            .members()
            .remove(session)
            .and_then(|id| projects.iter().find(|p| p.id == id));
        let others = chosen
            .or_else(|| project_for_path(&projects, &record.cwd))
            .map(|project| project.other_folders(&record.cwd))
            .unwrap_or_default();
        std::iter::once(record.cwd)
            .chain(others)
            .map(PathBuf::from)
            .collect()
    }

    /// The folders the `@` menu searches on the new-thread screen of `project`: a project's own
    /// folders, the primary first; an automatic project is its one folder. Blocking.
    pub fn mention_folders_of_project(&self, project: &str) -> Vec<PathBuf> {
        match self.projects().into_iter().find(|p| p.id == project) {
            Some(found) => found.folders.into_iter().map(PathBuf::from).collect(),
            // Only a full path: a stale id must not be read against the app's own folder.
            None if Path::new(project).is_absolute() => vec![PathBuf::from(project)],
            None => Vec::new(),
        }
    }

    /// The folders the right panel may show for thread `session` ([`ThreadFolders`], CP11.15): of
    /// the project the sidebar lists it under (the one it was put in by choice, else the one
    /// holding its folder unless the thread is kept out: [`tree_with`]'s rule), and its own. The
    /// panel reads and writes in these folders and no other. An error for a thread that is gone.
    /// Blocking.
    pub fn thread_folders(&self, session: &str) -> anyhow::Result<ThreadFolders> {
        let record = self
            .runtime
            .store()
            .session(session)?
            .context("That thread no longer exists.")?;
        let projects = self.projects();
        let chosen = self
            .project_data
            .members()
            .remove(session)
            .and_then(|id| projects.iter().find(|p| p.id == id));
        let by_folder = || {
            (!self.project_data.kept_out().contains(session))
                .then(|| project_for_path(&projects, &record.cwd))
                .flatten()
        };
        let project = chosen.or_else(by_folder);
        Ok(ThreadFolders::new(
            project.map(|p| p.folders.as_slice()).unwrap_or_default(),
            &record.cwd,
        ))
    }

    /// Puts a session in a project by choice (`None`: back to its folder's project). Blocking.
    pub fn set_session_project(&self, session: &str, project: Option<&str>) -> anyhow::Result<()> {
        self.project_data.set_member(session, project)
    }

    /// Why `projects.json` is not being read or written, when it is broken.
    pub fn project_data_problem(&self) -> Option<String> {
        self.project_data.broken()
    }

    /// The folder the folderless sessions' own folders are in (`<data>/scratch`).
    pub fn scratch_root(&self) -> String {
        self.data_dir.join("scratch").display().to_string()
    }

    /// Whether session `id` works in its own scratch folder (it has no project folder).
    pub fn is_scratch_session(&self, id: &str, cwd: &str) -> bool {
        self.runtime.is_scratch_cwd(id, cwd)
    }
}

#[cfg(test)]
mod removal_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct Row(&'static str, String, f64);

    impl TreeRow for Row {
        fn cwd(&self) -> &str {
            &self.1
        }
        fn last_active(&self) -> Option<f64> {
            Some(self.2)
        }
    }

    fn ids<'a>(rows: &[&'a Row]) -> Vec<&'a str> {
        rows.iter().map(|r| r.0).collect()
    }

    fn mine(folder: &str) -> Project {
        Project {
            id: "prj_1".into(),
            name: "Mine".into(),
            folders: vec![folder.into()],
            created_at: 1,
        }
    }

    #[test]
    fn sessions_go_to_their_project_then_their_repository_then_home() {
        let repo = env!("CARGO_MANIFEST_DIR").to_string();
        let elsewhere = athena_testdir::tempdir().unwrap();
        let rows = vec![
            Row("a", "C:/work/mine/src".into(), 3.0),
            Row("b", repo, 2.0),
            Row("c", elsewhere.path().display().to_string(), 1.0),
        ];
        let tree = tree(&[mine("C:/work/mine")], &rows);
        assert_eq!(tree.nodes[0].kind, NodeKind::NoProject);
        assert_eq!(ids(&tree.nodes[0].sessions), ["c"]);
        assert_eq!(tree.nodes[1].label, "Mine");
        assert_eq!(ids(&tree.nodes[1].sessions), ["a"]);
        // The declared folder shows as a repo, the session's folder under it doesn't add one.
        assert_eq!(tree.nodes[1].repos.len(), 2);
        assert_eq!(tree.nodes[2].kind, NodeKind::Auto);
        assert_eq!(ids(&tree.nodes[2].sessions), ["b"]);
        assert_eq!(tree.nodes[2].repos[0].kind, RepoKind::Lane { is_git: true });
        assert_eq!(ids(&tree.scoped), ["a", "b", "c"]);
    }

    #[test]
    fn one_folder_is_one_entry_however_it_is_spelled() {
        // A declared folder with backslashes; sessions recorded with slashes, other case, a
        // trailing separator: one repo with all of them, not one per spelling.
        let rows = vec![
            Row("a", "C:/work/mine".into(), 2.0),
            Row("b", r"c:\Work\Mine\".into(), 1.0),
        ];
        let built = tree(&[mine(r"C:\work\mine")], &rows);
        let node = &built.nodes[0];
        assert_eq!(node.label, "Mine");
        assert_eq!(node.repos.len(), 1, "{:?}", node.repos);
        assert_eq!(ids(&node.repos[0].sessions), ["a", "b"]);

        // An automatic project (this repository) reached with both kinds of slashes.
        let repo = env!("CARGO_MANIFEST_DIR");
        let rows = vec![
            Row("c", repo.replace('\\', "/"), 2.0),
            Row("d", repo.replace('/', r"\"), 1.0),
        ];
        let built = tree(&[], &rows);
        assert_eq!(built.nodes.len(), 1, "{:?}", built.nodes);
        assert_eq!(built.nodes[0].repos.len(), 1);
        assert_eq!(built.nodes[0].sessions.len(), 2);
    }

    #[derive(Debug)]
    struct IdRow(&'static str, String);

    impl TreeRow for IdRow {
        fn cwd(&self) -> &str {
            &self.1
        }
        fn last_active(&self) -> Option<f64> {
            Some(1.0)
        }
        fn id(&self) -> &str {
            self.0
        }
    }

    #[test]
    fn members_go_to_their_chosen_project_and_scratch_sessions_make_no_repository() {
        // The scratch folder inside this repository: by path alone its sessions would make an
        // automatic project of the repository.
        let scratch = format!("{}/target/x/scratch", env!("CARGO_MANIFEST_DIR"));
        let empty = Project {
            id: "prj_box".into(),
            name: "Box".into(),
            folders: vec![],
            created_at: 1,
        };
        let rows = vec![
            IdRow("in-box", format!("{scratch}/in-box")),
            IdRow("loose", format!("{scratch}/loose")),
            IdRow("moved", "C:/work/mine/src".into()),
            IdRow("stale", format!("{scratch}/stale")),
        ];
        let members: HashMap<String, String> = [
            ("in-box", "prj_box"),
            ("moved", "prj_box"),
            ("stale", "prj_gone"),
        ]
        .into_iter()
        .map(|(s, p)| (s.to_string(), p.to_string()))
        .collect();
        let placement = Placement {
            members: Some(&members),
            scratch: Some(&scratch),
            kept_out: None,
        };
        let built = tree_with(&[mine("C:/work/mine"), empty], &rows, &placement);
        let label_ids: Vec<(&str, Vec<&str>)> = built
            .nodes
            .iter()
            .map(|n| (n.label.as_str(), n.sessions.iter().map(|s| s.0).collect()))
            .collect();
        assert_eq!(
            label_ids,
            [
                (NO_PROJECT_LABEL, vec!["loose", "stale"]),
                ("Mine", vec![]),
                ("Box", vec!["in-box", "moved"]),
            ]
        );
        // The box's folderless sessions share one lane; no repository came from the scratch.
        let lanes: Vec<&str> = built.nodes[2]
            .repos
            .iter()
            .map(|r| r.label.as_str())
            .collect();
        assert_eq!(lanes, [NO_FOLDER_LABEL, "src"]);
        // Without a placement, the same rows are placed by path, as before.
        let plain = tree(&[mine("C:/work/mine")], &rows);
        assert_eq!(
            plain
                .nodes
                .iter()
                .find(|n| n.label == "Mine")
                .unwrap()
                .sessions
                .len(),
            1
        );
    }

    /// CP10.2: two projects with one folder: a thread recorded in either is placed in that one.
    #[test]
    fn two_projects_with_one_folder_place_a_thread_by_its_record() {
        let two = Project {
            id: "prj_2".into(),
            name: "Two".into(),
            folders: vec!["C:/work/mine".into()],
            created_at: 2,
        };
        let rows = vec![
            IdRow("in-two", "C:/work/mine/src".into()),
            IdRow("in-one", "C:/work/mine".into()),
        ];
        let members: HashMap<String, String> = [("in-two", "prj_2"), ("in-one", "prj_1")]
            .into_iter()
            .map(|(s, p)| (s.to_string(), p.to_string()))
            .collect();
        let placement = Placement {
            members: Some(&members),
            scratch: None,
            kept_out: None,
        };
        let built = tree_with(&[mine("C:/work/mine"), two], &rows, &placement);
        let by_label: Vec<(&str, Vec<&str>)> = built
            .nodes
            .iter()
            .map(|n| (n.label.as_str(), n.sessions.iter().map(|s| s.0).collect()))
            .collect();
        assert_eq!(
            by_label,
            [
                ("Mine", vec!["in-one"]),
                ("Two", vec!["in-two"]),
            ]
        );
    }

    /// CP11.8: a thread of a removed project goes to Home, from a user's project or a repository
    /// alike; a project that has it by choice still takes it.
    #[test]
    fn threads_kept_out_go_home_unless_a_project_has_them() {
        let repo = env!("CARGO_MANIFEST_DIR").to_string();
        let rows = vec![
            IdRow("kept-mine", "C:/work/mine/src".into()),
            IdRow("kept-repo", repo.clone()),
            IdRow("moved", repo.clone()),
            IdRow("free", repo),
        ];
        let kept: HashSet<String> = ["kept-mine", "kept-repo", "moved"]
            .into_iter()
            .map(str::to_string)
            .collect();
        let members: HashMap<String, String> = [("moved".to_string(), "prj_1".to_string())].into();
        let placement = Placement {
            members: Some(&members),
            scratch: None,
            kept_out: Some(&kept),
        };
        let built = tree_with(&[mine("C:/work/mine")], &rows, &placement);
        let nodes: Vec<(NodeKind, Vec<&str>)> = built
            .nodes
            .iter()
            .map(|n| (n.kind, n.sessions.iter().map(|s| s.0).collect()))
            .collect();
        assert_eq!(
            nodes,
            [
                (NodeKind::NoProject, vec!["kept-mine", "kept-repo"]),
                (NodeKind::Project, vec!["moved"]),
                (NodeKind::Auto, vec!["free"]),
            ]
        );
    }

    #[test]
    fn previews_are_the_newest_and_the_node_knows_its_last_activity() {
        let dir = athena_testdir::tempdir().unwrap();
        let cwd = dir.path().display().to_string();
        let rows = vec![
            Row("old", cwd.clone(), 1.0),
            Row("new", cwd.clone(), 9.0),
            Row("mid", cwd, 5.0),
        ];
        let built = tree(&[], &rows);
        let home = &built.nodes[0];
        assert_eq!(ids(&home.previews(2)), ["new", "mid"]);
        assert_eq!(home.last_active(), 9.0);
        assert_eq!(ids(&home.repos[0].sessions), ["new", "mid", "old"]);
    }
}
