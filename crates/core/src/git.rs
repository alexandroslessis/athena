//! Running system `git` without a window, a prompt or stdin, and the coding rail's git reads: the
//! working tree's branch and changes (`repo_status`), a ref's commit, the porcelain parsing the
//! review pane shares. A folder that isn't a repository answers empty.
//!
//! A thread's checkouts go through [`crate::Core`] ([`crate::Core::switch_thread_branch`],
//! [`crate::Core::create_thread_branch`]): they change the files under every thread working in that
//! work tree, so they are refused while one of them runs (CP11.8). The check is here, beside the
//! switch, so no front end can leave it out.

use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// `CREATE_NO_WINDOW`: no console flashes for a child process.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// How long a `git` (or `gh`) child may run before it is killed. A repository on a dead network
/// share, an `fsmonitor` that never answers or a credential helper waiting on a prompt would
/// otherwise block its caller (a background thread per call) for ever.
pub const GIT_TIMEOUT: Duration = Duration::from_secs(30);

/// How a limited child ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Ran {
    /// It exited by itself: `(succeeded, stdout, stderr)`.
    Exited(bool, String, String),
    /// It ran past the limit and was killed.
    TimedOut,
    /// It could not be started: the reason.
    NotStarted(String),
}

/// Runs `command` with piped output and no stdin, killing it when it runs past `limit`. The
/// pipes are read on their own threads (a full pipe would stall the child); after a kill they are
/// given a moment and then abandoned, since a grandchild that inherited them (`git`'s helpers)
/// may hold them open for as long as it lives.
pub fn run_limited(command: &mut Command, limit: Duration) -> Ran {
    use std::sync::mpsc;
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => return Ran::NotStarted(error.to_string()),
    };
    fn drain(pipe: Option<impl std::io::Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let mut data = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut data);
            }
            let _ = send.send(data);
        });
        receive
    }
    let (stdout, stderr) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                // The whole tree: `git` starts helpers (credential managers, hooks, `ssh`,
                // pagers) that would otherwise live on, holding locks and the pipes. Found
                // through the live parent, so before the parent itself is killed.
                kill_tree(child.id());
                let _ = child.kill();
                let _ = child.wait();
                // The pipes may still be open (a process that left the tree): a short grace,
                // then leave them.
                let _ = stdout.recv_timeout(Duration::from_millis(200));
                return Ran::TimedOut;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(error) => {
                kill_tree(child.id());
                let _ = child.kill();
                return Ran::NotStarted(error.to_string());
            }
        }
    };
    // The child has exited; what it wrote is in the pipes already unless a helper keeps them.
    let grace = Duration::from_secs(2).max(deadline.saturating_duration_since(Instant::now()));
    let text = |receive: mpsc::Receiver<Vec<u8>>| {
        receive
            .recv_timeout(grace)
            .map(|data| String::from_utf8_lossy(&data).into_owned())
            .unwrap_or_default()
    };
    let (out, err) = (text(stdout), text(stderr));
    Ran::Exited(status.success(), out, err)
}

/// Kills process `pid` and every process it started (`taskkill /T /F`, from System32 by its full
/// path so a `taskkill` on the `PATH` is never the one run). Called while `pid` is still alive:
/// `taskkill` finds the tree through the live parent.
fn kill_tree(pid: u32) {
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let taskkill = Path::new(&system).join("System32").join("taskkill.exe");
    let _ = Command::new(taskkill)
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

/// `(succeeded, stdout)` of `git args` in `cwd`, or `Err` with a reason when `git` could not be
/// started or ran past `limit` and was killed.
pub fn git_timed(cwd: &Path, args: &[&str], limit: Duration) -> Result<(bool, String), String> {
    git_program("git", cwd, args, limit)
}

/// [`git_timed`] for any `program` (the seam the timeout test uses with a slow script).
pub fn git_program(
    program: &str,
    cwd: &Path,
    args: &[&str],
    limit: Duration,
) -> Result<(bool, String), String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0");
    match run_limited(&mut command, limit) {
        Ran::Exited(ok, out, _) => Ok((ok, out)),
        Ran::TimedOut => {
            tracing::warn!("{program} {} timed out after {limit:?}", args.join(" "));
            Err(format!(
                "{program} {} did not answer within {} s and was stopped",
                args.first().copied().unwrap_or(""),
                limit.as_secs()
            ))
        }
        Ran::NotStarted(reason) => Err(reason),
    }
}

/// `(succeeded, stdout)` of `git args` in `cwd`. A `git` that runs past [`GIT_TIMEOUT`] is killed
/// and answers as a failure (`(false, "")`), like one that is not installed.
pub fn git(cwd: &Path, args: &[&str]) -> (bool, String) {
    git_timed(cwd, args, GIT_TIMEOUT).unwrap_or((false, String::new()))
}

/// `git args`' output, trimmed; empty when it failed.
pub fn git_line(cwd: &Path, args: &[&str]) -> String {
    let (ok, out) = git(cwd, args);
    if ok {
        out.trim().to_string()
    } else {
        String::new()
    }
}

/// How long a file list waits for [`tracked_files`]: it is drawn without the answer after that.
const TRACKED_TIMEOUT: Duration = Duration::from_secs(10);

/// The files git tracks below `dir`, relative to it with `/`. The repository is the innermost one
/// `dir` is in. Empty outside a repository, without `git`, or when it does not answer in time.
/// Blocking.
///
/// All of them, not only the ones an ignore rule matches (`--ignored`): for that git tries its
/// rules on every tracked file, which took 2.7 s in a repository of 100,000 files against 0.13 s.
pub fn tracked_files(dir: &Path) -> Vec<String> {
    // No `.git` on the way up: no child process to start.
    if !dir
        .ancestors()
        .any(|a| std::fs::symlink_metadata(a.join(".git")).is_ok())
    {
        return Vec::new();
    }
    // `core.fsmonitor` names a program in the repository's own config; a file list runs none.
    let args = ["-c", "core.fsmonitor=false", "ls-files", "-z", "--cached"];
    match git_timed(dir, &args, TRACKED_TIMEOUT) {
        Ok((true, out)) => out
            .split('\0')
            .filter(|file| !file.is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

/// What is checked out in a folder (the line under the native composer, CP8.7; ours).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Head {
    /// On a branch (also one with no commit yet).
    Branch(String),
    /// On no branch: the commit's short hash.
    Detached(String),
}

/// A repository's [`Head`] and the folder that says so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkout {
    pub head: Head,
    /// The repository's git folder (a linked worktree's own one): its `HEAD` file changes when
    /// another branch is checked out.
    pub git_dir: PathBuf,
}

/// The checkout `cwd` is in; `None` outside a repository. Two or three short `git` calls:
/// blocking.
pub fn checkout(cwd: &Path) -> Option<Checkout> {
    if !cwd.is_dir() {
        return None;
    }
    let git_dir = git_line(cwd, &["rev-parse", "--absolute-git-dir"]);
    if git_dir.is_empty() {
        return None;
    }
    let branch = git_line(cwd, &["symbolic-ref", "--quiet", "--short", "HEAD"]);
    let head = if branch.is_empty() {
        let commit = git_line(cwd, &["rev-parse", "--short", "HEAD"]);
        (!commit.is_empty()).then_some(Head::Detached(commit))?
    } else {
        Head::Branch(branch)
    };
    Some(Checkout {
        head,
        git_dir: PathBuf::from(git_dir),
    })
}

/// `git args` in `cwd`, for a command that changes something: its output, or what git said on
/// stderr (credentials in URLs masked) so the user can be told why it refused. `english` asks for
/// git's untranslated messages, for the one answer this module reads (a branch "not fully merged").
fn git_checked(cwd: &Path, args: &[&str], english: bool) -> Result<String, String> {
    git_checked_within(cwd, args, english, GIT_TIMEOUT)
}

/// How long a checkout (`git switch`) may run: it rewrites the working tree, which in a large
/// repository on Windows (an antivirus scanning every file) can take longer than [`GIT_TIMEOUT`],
/// and a checkout killed half way leaves the tree between two branches and `index.lock` behind.
/// Still limited, so a git that hangs does not hold the card for ever.
pub const CHECKOUT_TIMEOUT: Duration = Duration::from_secs(600);

/// [`git_checked`] for a command that rewrites the working tree: [`CHECKOUT_TIMEOUT`], and a
/// timeout that says what may be left behind.
fn git_checkout(cwd: &Path, args: &[&str]) -> Result<(), String> {
    git_checked_within(cwd, args, false, CHECKOUT_TIMEOUT).map(drop).map_err(|why| {
        if why.starts_with("git did not answer") {
            format!(
                "{why}. The checkout may be half done: run `git status` in the folder, and if \
                 git says another git process seems to be running, delete `.git/index.lock`."
            )
        } else {
            why
        }
    })
}

fn git_checked_within(
    cwd: &Path,
    args: &[&str],
    english: bool,
    limit: Duration,
) -> Result<String, String> {
    let mut command = Command::new("git");
    command
        .args(args)
        .current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0");
    if english {
        command.env("LC_ALL", "C").env("LANGUAGE", "C");
    }
    match run_limited(&mut command, limit) {
        Ran::Exited(true, out, _) => Ok(out),
        Ran::Exited(false, out, err) => {
            let why = [err.trim(), out.trim()]
                .into_iter()
                .find(|text| !text.is_empty())
                .unwrap_or("git failed")
                .to_string();
            Err(crate::git_review::mask_credentials(&why))
        }
        Ran::TimedOut => Err(format!(
            "git did not answer within {} s and was stopped",
            limit.as_secs()
        )),
        Ran::NotStarted(reason) => Err(format!("git could not be started: {reason}")),
    }
}

/// One branch of a repository, as the branch selector lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    /// `main`, `feature/x`; a remote one with its remote (`origin/feature/x`).
    pub name: String,
    /// A remote-tracking branch (`refs/remotes/`).
    pub remote: bool,
    /// The branch `HEAD` is on.
    pub current: bool,
    /// When its last commit was made (unix seconds) and that commit's subject.
    pub committed: i64,
    pub subject: String,
}

/// The branches of a repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Branches {
    /// The local ones (the current one first, then by last commit, newest first), then the remote
    /// ones (newest first). A remote branch that a local one tracks is left out, as in Zed.
    pub branches: Vec<Branch>,
    /// The repository's default branch (`main`), when it has one that exists.
    pub default_branch: Option<String>,
}

/// Every local and remote-tracking branch of the repository `cwd` is in. Blocking.
pub fn branches(cwd: &Path) -> Result<Branches, String> {
    const FORMAT: &str = "--format=%(HEAD)%00%(refname)%00%(upstream)%00%(symref)%00\
                          %(committerdate:unix)%00%(contents:subject)";
    let out = git_checked(cwd, &["for-each-ref", FORMAT, "refs/heads", "refs/remotes"], false)?;
    let mut found = Vec::new();
    let mut tracked = std::collections::HashSet::new();
    for line in out.lines() {
        let fields: Vec<&str> = line.splitn(6, '\0').collect();
        let [head, reference, upstream, symref, committed, subject] = fields[..] else {
            continue;
        };
        // `origin/HEAD` names another branch.
        if !symref.is_empty() {
            continue;
        }
        let (name, remote) = if let Some(name) = reference.strip_prefix("refs/heads/") {
            if !upstream.is_empty() {
                tracked.insert(upstream.to_string());
            }
            (name, false)
        } else if let Some(name) = reference.strip_prefix("refs/remotes/") {
            (name, true)
        } else {
            continue;
        };
        found.push(Branch {
            name: name.to_string(),
            remote,
            current: head == "*",
            committed: committed.parse().unwrap_or(0),
            subject: subject.to_string(),
        });
    }
    found.retain(|b| !(b.remote && tracked.contains(&format!("refs/remotes/{}", b.name))));
    found.sort_by(|a, b| {
        (a.remote, !a.current, std::cmp::Reverse(a.committed), &a.name).cmp(&(
            b.remote,
            !b.current,
            std::cmp::Reverse(b.committed),
            &b.name,
        ))
    });
    Ok(Branches {
        branches: found,
        default_branch: default_branch(cwd).filter(|name| default_ref(cwd, name).is_some()),
    })
}

fn ref_exists(cwd: &Path, reference: &str) -> bool {
    git(cwd, &["show-ref", "--verify", "--quiet", reference]).0
}

/// The full ref a new branch "from `name`" starts at: the local branch, else `origin`'s.
fn default_ref(cwd: &Path, name: &str) -> Option<String> {
    [
        format!("refs/heads/{name}"),
        format!("refs/remotes/origin/{name}"),
    ]
    .into_iter()
    .find(|reference| ref_exists(cwd, reference))
}

/// A branch name may come from a repository or be typed: one that git would read as an option is
/// never passed on.
fn not_an_option(name: &str) -> Result<(), String> {
    if name.is_empty() || name.starts_with('-') {
        return Err(format!("\"{name}\" is not a valid branch name."));
    }
    Ok(())
}

/// Checks `name` out (`git switch`, so git decides about uncommitted changes: it carries them
/// along, or refuses and changes nothing). A `remote` branch (`origin/x`) is checked out as the
/// local branch `x`, made to track it if there is none. An existing `x` is switched to as it is:
/// never moved or reset to the remote's commit (its own commits stay), and made to track the
/// remote one only when it tracks nothing yet (Zed sets the upstream in every case; an upstream
/// the user chose is not replaced here). The upstream is set after the checkout, so a refused
/// checkout changes nothing. Blocking.
pub fn switch_branch(cwd: &Path, name: &str, remote: bool) -> Result<(), String> {
    not_an_option(name)?;
    let gone = || format!("The branch {name} no longer exists.");
    if !remote {
        if !ref_exists(cwd, &format!("refs/heads/{name}")) {
            return Err(gone());
        }
        return git_checkout(cwd, &["switch", "--no-guess", name]);
    }
    let upstream = format!("refs/remotes/{name}");
    if !ref_exists(cwd, &upstream) {
        return Err(gone());
    }
    let local = name.split_once('/').map(|(_, local)| local).ok_or_else(gone)?;
    not_an_option(local)?;
    if ref_exists(cwd, &format!("refs/heads/{local}")) {
        git_checkout(cwd, &["switch", "--no-guess", local])?;
        let tracks = format!("branch.{local}.merge");
        if git(cwd, &["config", "--get", &tracks]).1.trim().is_empty() {
            let set = format!("--set-upstream-to={upstream}");
            git_checked(cwd, &["branch", &set, "--", local], false)?;
        }
        Ok(())
    } else {
        git_checkout(cwd, &["switch", "-c", local, "--track", &upstream])
    }
}

/// Makes the branch `name` and checks it out, from `HEAD`, or from the branch `base` (the default
/// branch: the local one, else `origin`'s; the new branch does not track it). Blocking.
pub fn create_branch(cwd: &Path, name: &str, base: Option<&str>) -> Result<(), String> {
    not_an_option(name)?;
    // `refs/heads/` in front, so the name cannot be read as anything else.
    if name == "HEAD" || !git(cwd, &["check-ref-format", &format!("refs/heads/{name}")]).0 {
        return Err(format!("\"{name}\" is not a valid branch name."));
    }
    let mut args = vec!["switch", "--no-track", "-c", name];
    let start;
    if let Some(base) = base {
        start = default_ref(cwd, base).ok_or_else(|| format!("The branch {base} no longer exists."))?;
        args.push(&start);
    }
    git_checkout(cwd, &args)
}

/// Why a branch was not deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeleteError {
    /// It holds commits that are on no other branch: only a forced delete removes it.
    NotMerged,
    Failed(String),
}

/// Deletes the local branch `name` (`git branch -d`; with `force`, `-D`). git refuses the branch
/// that is checked out. Blocking.
pub fn delete_branch(cwd: &Path, name: &str, force: bool) -> Result<(), DeleteError> {
    not_an_option(name).map_err(DeleteError::Failed)?;
    let flag = if force { "-D" } else { "-d" };
    git_checked(cwd, &["branch", flag, "--", name], true)
        .map(drop)
        .map_err(|why| {
            if !force && why.to_lowercase().contains("not fully merged") {
                DeleteError::NotMerged
            } else {
                DeleteError::Failed(why)
            }
        })
}

impl crate::Core {
    /// The folder the branch calls of thread `session` work in: one on disk, and not a scratch
    /// folder (git would find whatever repository lies above the data folder). Blocking.
    pub fn thread_branch_folder(&self, session: &str) -> Result<PathBuf, String> {
        let record = self
            .runtime
            .store()
            .session(session)
            .map_err(|e| format!("{e:#}"))?
            .ok_or_else(|| "That thread no longer exists.".to_string())?;
        if record.cwd.trim().is_empty() || self.is_scratch_session(session, &record.cwd) {
            return Err("This thread has no folder of its own.".to_string());
        }
        let folder = PathBuf::from(record.cwd);
        if !folder.is_dir() {
            return Err(format!("The folder {} is not on disk.", folder.display()));
        }
        Ok(folder)
    }

    /// [`switch_branch`] in thread `session`'s folder, refused while a turn runs there. Blocking.
    pub fn switch_thread_branch(
        &self,
        session: &str,
        name: &str,
        remote: bool,
    ) -> Result<(), String> {
        switch_branch(&self.idle_branch_folder(session)?, name, remote)
    }

    /// [`create_branch`] in thread `session`'s folder, refused while a turn runs there. Blocking.
    pub fn create_thread_branch(
        &self,
        session: &str,
        name: &str,
        base: Option<&str>,
    ) -> Result<(), String> {
        create_branch(&self.idle_branch_folder(session)?, name, base)
    }

    /// [`switch_branch`] in `folder`, for a thread that does not exist yet (the new-thread screen,
    /// CP12.10): refused while another thread runs in its work tree. Blocking.
    pub fn switch_folder_branch(
        &self,
        folder: &Path,
        name: &str,
        remote: bool,
    ) -> Result<(), String> {
        self.nobody_works_in(folder)?;
        switch_branch(folder, name, remote)
    }

    /// [`create_branch`] in `folder`, as [`Self::switch_folder_branch`]. Blocking.
    pub fn create_folder_branch(
        &self,
        folder: &Path,
        name: &str,
        base: Option<&str>,
    ) -> Result<(), String> {
        self.nobody_works_in(folder)?;
        create_branch(folder, name, base)
    }

    fn nobody_works_in(&self, folder: &Path) -> Result<(), String> {
        // No thread has the empty id, so every thread is another one.
        match self.running_beside("", folder)? {
            Some(title) => Err(format!(
                "\"{title}\" is running in this folder. Stop it or wait, then switch."
            )),
            None => Ok(()),
        }
    }

    /// [`Self::thread_branch_folder`] for a checkout: neither this thread nor another one in the
    /// same work tree may be running.
    fn idle_branch_folder(&self, session: &str) -> Result<PathBuf, String> {
        if self.is_busy(session) {
            return Err("A turn is running in this thread: switch after it ends.".to_string());
        }
        if let Some(running) = self.running_subagents(session, |_| true) {
            let (works, them) = match running.one {
                true => ("works", "it"),
                false => ("work", "them"),
            };
            return Err(format!(
                "{} still {works} in the background: stop {them} or wait, then switch.",
                running.at_the_start()
            ));
        }
        let folder = self.thread_branch_folder(session)?;
        if let Some(title) = self.running_beside(session, &folder)? {
            return Err(format!(
                "\"{title}\" is running in this folder. Stop it or wait, then switch."
            ));
        }
        Ok(folder)
    }

    fn is_busy(&self, session: &str) -> bool {
        self.is_live(session) || self.runtime.is_running(session)
    }

    /// They edit files of the thread's folder with no turn running (CP11.25).
    fn has_background_subagents(&self, session: &str) -> bool {
        let running = self.runtime.subagents().background_calls(session);
        !running.is_empty()
    }

    /// The title of another running thread whose files a checkout in `folder` would change: one
    /// working in the same work tree (the folder itself, however it is spelled, or another
    /// folder of that repository; a worktree of its own is another tree).
    fn running_beside(&self, session: &str, folder: &Path) -> Result<Option<String>, String> {
        let tree = work_tree(folder);
        let sessions = self
            .runtime
            .store()
            .list_sessions(100_000)
            .map_err(|e| format!("{e:#}"))?;
        Ok(sessions
            .iter()
            .filter(|other| other.id != session)
            .filter(|other| self.is_busy(&other.id) || self.has_background_subagents(&other.id))
            .filter(|other| !self.is_scratch_session(&other.id, &other.cwd))
            .find(|other| work_tree(Path::new(&other.cwd)) == tree)
            .map(crate::projects::thread_title))
    }
}

/// What a checkout in `folder` changes, as one key: the work tree it is in (the folder itself
/// outside a repository), with links, short names, case and slashes resolved.
fn work_tree(folder: &Path) -> String {
    let resolved = |path: &Path| {
        let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        real.display().to_string()
    };
    let real = resolved(folder);
    // A mapped network drive resolves to its share, which `git_root` does not look into: there the
    // root is found by the drive's letter.
    let root = crate::projects::git_root(&real)
        .or_else(|| {
            crate::projects::git_root(&folder.display().to_string())
                .map(|root| resolved(Path::new(&root)))
        })
        .unwrap_or(real);
    crate::projects::path_key(&root)
}

/// The changed-file list's cap.
const FILE_CAP: usize = 200;
/// The size past which an untracked file counts as 0 lines (`_UNTRACKED_LINE_MAX_BYTES`).
const UNTRACKED_LINE_MAX_BYTES: u64 = 1024 * 1024;

/// `git rev-parse <ref>` (HEAD by default): the commit, or `None` outside a repository.
pub fn rev_parse(cwd: &Path, reference: Option<&str>) -> Option<String> {
    Some(git_line(cwd, &["rev-parse", reference.unwrap_or("HEAD")])).filter(|sha| !sha.is_empty())
}

/// `old => new` and `dir/{old => new}/f` name the new path (`resolve_rename_path`).
pub fn renamed_to(raw: &str) -> String {
    let path = raw.trim();
    if !path.contains(" => ") {
        return path.to_string();
    }
    if let Some((head, tail)) = path.split_once('{') {
        if let Some((inner, suffix)) = tail.split_once('}') {
            let to = inner.split_once(" => ").map_or(inner, |(_, to)| to);
            return format!("{head}{to}{suffix}").replace("//", "/");
        }
    }
    path.rsplit(" => ")
        .next()
        .unwrap_or(path)
        .trim()
        .to_string()
}

/// One changed path of `git status --porcelain=v2 -z` as `(tag, xy, path)` (`_walk_entries`).
pub fn entries(raw: &str) -> Vec<(char, String, String)> {
    let mut out = Vec::new();
    let mut records = raw.split('\0');
    while let Some(record) = records.next() {
        let Some(tag) = record.chars().next() else {
            continue;
        };
        let fields: Vec<&str> = record.split(' ').collect();
        match tag {
            '?' => out.push(('?', "??".into(), record[2.min(record.len())..].to_string())),
            'u' => out.push((
                'u',
                fields.get(1).copied().unwrap_or("").into(),
                record.splitn(11, ' ').last().unwrap_or("").into(),
            )),
            '1' | '2' => {
                let path = record
                    .splitn(if tag == '1' { 9 } else { 10 }, ' ')
                    .last()
                    .unwrap_or("");
                if tag == '2' {
                    // A rename/copy's origin path is the next record.
                    records.next();
                }
                out.push((
                    tag,
                    fields.get(1).copied().unwrap_or("").into(),
                    renamed_to(path),
                ));
            }
            _ => {}
        }
    }
    out
}

/// An untracked file's line count (its `+N`); binary or oversized files count 0.
pub fn untracked_lines(cwd: &Path, relative: &str) -> u64 {
    let path = cwd.join(relative);
    let Ok(meta) = std::fs::metadata(&path) else {
        return 0;
    };
    if !meta.is_file() || meta.len() > UNTRACKED_LINE_MAX_BYTES {
        return 0;
    }
    let Ok(data) = std::fs::read(&path) else {
        return 0;
    };
    if data.contains(&0) {
        return 0;
    }
    let lines = data.iter().filter(|&&b| b == b'\n').count() as u64;
    if !data.is_empty() && !data.ends_with(b"\n") {
        lines + 1
    } else {
        lines
    }
}

/// The repository's trunk ("main", "master"â€¦), preferring origin's default branch.
pub fn default_branch(cwd: &Path) -> Option<String> {
    let head = git_line(cwd, &["rev-parse", "--abbrev-ref", "origin/HEAD"]);
    if !head.is_empty() && head != "origin/HEAD" {
        return head.split_once('/').map(|(_, name)| name.to_string());
    }
    [
        "refs/heads/main",
        "refs/heads/master",
        "refs/remotes/origin/main",
        "refs/remotes/origin/master",
    ]
    .into_iter()
    .find(|reference| git(cwd, &["rev-parse", "--verify", "--quiet", reference]).0)
    .and_then(|reference| reference.rsplit('/').next().map(str::to_string))
}

/// One changed path in the working tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStatus {
    pub path: String,
    pub staged: bool,
    pub unstaged: bool,
    pub untracked: bool,
    pub conflicted: bool,
}

/// The coding rail's status of a repository (`RepoStatus`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoStatus {
    /// `None` when detached.
    pub branch: Option<String>,
    pub default_branch: Option<String>,
    pub detached: bool,
    /// The branch's upstream (`origin/main`, `# branch.upstream`); `None` without one. Additive
    /// (CP8.2): the native thread details' Push needs to know there is somewhere to push to.
    pub upstream: Option<String>,
    pub ahead: i64,
    pub behind: i64,
    /// Every changed path (the page shows the first [`RepoStatus::FILE_CAP`]), the files in a new
    /// folder one by one.
    pub files: Vec<FileStatus>,
}

impl RepoStatus {
    /// The changed-file list's cap.
    pub const FILE_CAP: usize = FILE_CAP;

    /// How many changed paths `flag` holds for.
    pub fn count(&self, flag: impl Fn(&FileStatus) -> bool) -> usize {
        self.files.iter().filter(|f| flag(f)).count()
    }
}

/// The working tree's branch and changes (`repo_status`); `None` outside a repository. The
/// changed lines are not here: one place counts them, [`crate::git_review::review_stats`], for
/// the header, the details card and the diff panel alike (they said three different numbers).
pub fn repo_status(cwd: &Path) -> Option<RepoStatus> {
    if !cwd.is_dir() {
        return None;
    }
    let (ok, raw) = git(cwd, &["status", "--porcelain=v2", "--branch", "--untracked-files=all", "-z"]);
    if !ok {
        return None;
    }
    let (mut branch, mut detached, mut ahead, mut behind) = (None, false, 0i64, 0i64);
    let mut upstream = None;
    for record in raw.split('\0') {
        if let Some(head) = record.strip_prefix("# branch.head ") {
            detached = head == "(detached)";
            branch = (!detached).then(|| head.to_string());
        } else if let Some(name) = record.strip_prefix("# branch.upstream ") {
            upstream = Some(name.to_string());
        } else if let Some(counts) = record.strip_prefix("# branch.ab ") {
            for token in counts.split_whitespace() {
                if let Some(n) = token.strip_prefix('+') {
                    ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = token.strip_prefix('-') {
                    behind = n.parse().unwrap_or(0);
                }
            }
        }
    }
    let files = entries(&raw)
        .into_iter()
        .map(|(tag, xy, path)| {
            let mut codes = xy.chars();
            let (x, y) = (codes.next().unwrap_or('.'), codes.next().unwrap_or('.'));
            let tracked = tag == '1' || tag == '2';
            FileStatus {
                path,
                staged: tracked && x != '.' && x != '?',
                unstaged: tag == '?' || (tracked && y != '.' && y != '?'),
                untracked: tag == '?',
                conflicted: tag == 'u',
            }
        })
        .collect();
    Some(RepoStatus {
        branch,
        default_branch: default_branch(cwd),
        detached,
        upstream,
        ahead,
        behind,
        files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tracked_files_of_a_folder_are_named_relative_to_it() {
        let dir = athena_testdir::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("build/é dir")).unwrap();
        for file in [
            "build/config.mk",
            "build/é dir/a b.txt",
            "build/junk.o",
            "plain.rs",
        ] {
            std::fs::write(root.join(file), "x").unwrap();
        }
        std::fs::write(root.join(".gitignore"), "build/\n").unwrap();
        // Outside a repository there is nothing to ask.
        assert!(tracked_files(root).is_empty());
        assert!(git(root, &["init", "-q"]).0);
        assert!(
            git(
                root,
                &[
                    "add",
                    "-f",
                    "plain.rs",
                    "build/config.mk",
                    "build/é dir/a b.txt"
                ]
            )
            .0
        );
        assert_eq!(
            tracked_files(root),
            ["build/config.mk", "build/é dir/a b.txt", "plain.rs"]
        );
        // From a folder: its own files only, named from there.
        assert_eq!(
            tracked_files(&root.join("build")),
            ["config.mk", "é dir/a b.txt"]
        );
    }

    #[test]
    fn a_hung_child_is_killed_at_the_limit() {
        let started = Instant::now();
        let mut command = Command::new("powershell");
        command.args(["-NoProfile", "-Command", "Start-Sleep -Seconds 60"]);
        assert_eq!(
            run_limited(&mut command, Duration::from_millis(400)),
            Ran::TimedOut
        );
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_hung_git_answers_with_an_error_even_when_a_helper_holds_its_pipes() {
        // A fake `git`: a script that starts a long-lived grandchild which inherits the pipes.
        let dir = athena_testdir::tempdir().unwrap();
        let script = dir.path().join("slow-git.cmd");
        std::fs::write(&script, "@echo off\r\nping -n 60 127.0.0.1 > nul\r\n").unwrap();
        let started = Instant::now();
        let error = git_program(
            script.to_str().unwrap(),
            dir.path(),
            &["status"],
            Duration::from_millis(500),
        )
        .unwrap_err();
        assert!(error.contains("did not answer"), "{error}");
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_timeout_kills_the_whole_process_tree() {
        // A fake `git` whose grandchild would write a file three seconds later: killed with
        // its parent, it never does.
        let dir = athena_testdir::tempdir().unwrap();
        let script = dir.path().join("tree-git.cmd");
        std::fs::write(
            &script,
            "@echo off\r\npowershell -NoProfile -Command \"Start-Sleep -Seconds 3; Set-Content -Path marker.txt -Value x\"\r\n",
        )
        .unwrap();
        let error = git_program(
            script.to_str().unwrap(),
            dir.path(),
            &["status"],
            Duration::from_millis(1500),
        )
        .unwrap_err();
        assert!(error.contains("did not answer"), "{error}");
        std::thread::sleep(Duration::from_secs(6));
        assert!(
            !dir.path().join("marker.txt").exists(),
            "the grandchild outlived the timeout"
        );
    }

    #[test]
    fn a_quick_git_is_not_disturbed_by_the_limit() {
        let dir = athena_testdir::tempdir().unwrap();
        let limit = Duration::from_secs(30);
        assert!(git_timed(dir.path(), &["init", "-q"], limit).unwrap().0);
        // A failure is still just `false`, and `git()` keeps its shape.
        assert!(!git(dir.path(), &["no-such-subcommand"]).0);
        let (ok, out) = git_timed(dir.path(), &["--version"], limit).unwrap();
        assert!(ok && out.starts_with("git version"));
        assert!(git_timed(dir.path(), &["--version"], limit).is_ok());
        assert!(git_program("no-such-program-xyz", dir.path(), &[], limit).is_err());
    }

    #[test]
    fn porcelain_records_name_each_changed_path() {
        let raw = "# branch.head main\0# branch.ab +2 -1\0\
                   1 .M N... 100644 100644 100644 aaa bbb src/main.rs\0\
                   2 R. N... 100644 100644 100644 aaa bbb R100 new name.rs\0old.rs\0\
                   ? notes.txt\0";
        let found = entries(raw);
        assert_eq!(found.len(), 3);
        assert_eq!(found[0], ('1', ".M".to_string(), "src/main.rs".to_string()));
        // A rename's origin record is skipped; spaces in a path survive.
        assert_eq!(found[1].2, "new name.rs");
        assert_eq!(found[2], ('?', "??".to_string(), "notes.txt".to_string()));
        assert_eq!(renamed_to("dir/{a.rs => b.rs}"), "dir/b.rs");
    }

    #[test]
    fn this_repository_reports_a_branch() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
        let status = repo_status(repo).expect("the crate lives in a git repository");
        assert!(status.branch.is_some() || status.detached);
        assert!(rev_parse(repo, None).is_some_and(|sha| sha.len() >= 40));
        assert!(repo_status(&std::env::temp_dir().join("athena-no-such-dir")).is_none());
    }

    #[test]
    fn a_checkout_is_a_branch_a_detached_commit_or_nothing() {
        let dir = athena_testdir::tempdir().unwrap();
        let repo = dir.path();
        // A folder inside no repository (the test folder is in %TEMP%).
        assert_eq!(checkout(repo), None);
        assert_eq!(checkout(&repo.join("missing")), None);
        git(repo, &["init", "-q", "-b", "trunk"]);
        let unborn = checkout(repo).unwrap();
        assert_eq!(unborn.head, Head::Branch("trunk".into()), "no commit yet");
        assert!(unborn.git_dir.join("HEAD").is_file(), "{unborn:?}");
        for (key, value) in [("user.email", "t@example.invalid"), ("user.name", "t")] {
            git(repo, &["config", key, value]);
        }
        git(repo, &["commit", "-q", "--allow-empty", "-m", "one"]);
        git(repo, &["checkout", "-q", "-b", "feature/x"]);
        assert_eq!(
            checkout(repo).unwrap().head,
            Head::Branch("feature/x".into())
        );
        git(repo, &["checkout", "-q", "--detach"]);
        let Head::Detached(commit) = checkout(repo).unwrap().head else {
            panic!("detached");
        };
        assert!(rev_parse(repo, None).unwrap().starts_with(&commit));
        // A linked worktree has its own HEAD.
        git(repo, &["worktree", "add", "-q", "wt", "trunk"]);
        let linked = checkout(&repo.join("wt")).unwrap();
        assert_eq!(linked.head, Head::Branch("trunk".into()));
        assert_ne!(linked.git_dir, unborn.git_dir);
        assert!(linked.git_dir.join("HEAD").is_file(), "{linked:?}");
    }

    /// A scratch repository on `main` with one commit of `a.txt`.
    fn scratch() -> (athena_testdir::TestDir, PathBuf) {
        let dir = athena_testdir::tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        assert!(git(&repo, &["init", "-q", "-b", "main"]).0);
        for (key, value) in [
            ("user.email", "t@example.invalid"),
            ("user.name", "t"),
            ("core.autocrlf", "false"),
        ] {
            git(&repo, &["config", key, value]);
        }
        commit(&repo, "a.txt", "one\n", "first", 1_000_000_000);
        (dir, repo)
    }

    fn commit(repo: &Path, file: &str, text: &str, subject: &str, when: i64) {
        std::fs::write(repo.join(file), text).unwrap();
        assert!(git(repo, &["add", file]).0);
        let date = format!("@{when} +0000");
        let status = Command::new("git")
            .args(["commit", "-q", "-m", subject])
            .current_dir(repo)
            .env("GIT_COMMITTER_DATE", &date)
            .env("GIT_AUTHOR_DATE", &date)
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .unwrap();
        assert!(status.success());
    }

    fn current(repo: &Path) -> String {
        git_line(repo, &["symbolic-ref", "--short", "HEAD"])
    }

    fn names(found: &Branches) -> Vec<&str> {
        found.branches.iter().map(|b| b.name.as_str()).collect()
    }

    #[test]
    fn branches_are_the_current_one_then_the_newest_then_the_remotes() {
        let (_dir, repo) = scratch();
        for (name, when) in [("old", 1_100_000_000), ("new", 1_300_000_000)] {
            git(&repo, &["switch", "-q", "-c", name, "main"]);
            commit(&repo, &format!("{name}.txt"), "x", &format!("{name} work"), when);
        }
        git(&repo, &["switch", "-q", "main"]);
        // Remote-tracking refs made by hand: `origin/main` is tracked by `main`, `origin/other`
        // by nothing, `origin/HEAD` only names another.
        git(&repo, &["remote", "add", "origin", "."]);
        git(&repo, &["update-ref", "refs/remotes/origin/main", "main"]);
        git(&repo, &["update-ref", "refs/remotes/origin/other", "old"]);
        git(&repo, &["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/main"]);
        git(&repo, &["branch", "-q", "--set-upstream-to=origin/main", "main"]);
        let found = branches(&repo).unwrap();
        assert_eq!(names(&found), ["main", "new", "old", "origin/other"]);
        assert!(found.branches[0].current && !found.branches[1].current);
        assert!(found.branches[3].remote && !found.branches[0].remote);
        assert_eq!(found.branches[1].subject, "new work");
        assert_eq!(found.branches[1].committed, 1_300_000_000);
        assert_eq!(found.default_branch.as_deref(), Some("main"));
        let outside = athena_testdir::tempdir().unwrap();
        assert!(branches(outside.path()).is_err());
    }

    #[test]
    fn a_switch_carries_changes_or_is_refused_and_changes_nothing() {
        let (_dir, repo) = scratch();
        git(&repo, &["switch", "-q", "-c", "other"]);
        commit(&repo, "a.txt", "two\n", "second", 1_100_000_000);
        git(&repo, &["switch", "-q", "main"]);
        // An untouched new file goes along.
        std::fs::write(repo.join("new.txt"), "n").unwrap();
        switch_branch(&repo, "other", false).unwrap();
        assert_eq!(current(&repo), "other");
        assert!(repo.join("new.txt").is_file());
        switch_branch(&repo, "main", false).unwrap();
        // A change the other branch would overwrite: refused, nothing moved.
        std::fs::write(repo.join("a.txt"), "mine\n").unwrap();
        let why = switch_branch(&repo, "other", false).unwrap_err();
        assert!(why.contains("a.txt"), "{why}");
        assert_eq!(current(&repo), "main");
        assert_eq!(std::fs::read_to_string(repo.join("a.txt")).unwrap(), "mine\n");
        assert!(switch_branch(&repo, "nothing", false).is_err());
    }

    #[test]
    fn a_remote_branch_makes_a_local_one_that_tracks_it() {
        let (_dir, repo) = scratch();
        git(&repo, &["switch", "-q", "-c", "there"]);
        commit(&repo, "a.txt", "two\n", "second", 1_100_000_000);
        git(&repo, &["switch", "-q", "main"]);
        git(&repo, &["remote", "add", "origin", "."]);
        git(&repo, &["update-ref", "refs/remotes/origin/topic/x", "there"]);
        // Refused: no local branch is left behind.
        std::fs::write(repo.join("a.txt"), "mine\n").unwrap();
        assert!(switch_branch(&repo, "origin/topic/x", true).is_err());
        assert_eq!(current(&repo), "main");
        assert!(!ref_exists(&repo, "refs/heads/topic/x"));
        std::fs::write(repo.join("a.txt"), "one\n").unwrap();
        switch_branch(&repo, "origin/topic/x", true).unwrap();
        assert_eq!(current(&repo), "topic/x");
        let upstream = || git_line(&repo, &["rev-parse", "--symbolic-full-name", "@{u}"]);
        assert_eq!(upstream(), "refs/remotes/origin/topic/x");
        // A local branch of that name that tracks nothing is switched to and tracks it.
        git(&repo, &["update-ref", "refs/remotes/origin/there", "there"]);
        switch_branch(&repo, "origin/there", true).unwrap();
        assert_eq!(current(&repo), "there");
        assert_eq!(upstream(), "refs/remotes/origin/there");
        // A local branch with commits of its own and another upstream: switched to as it is,
        // never moved to the remote's commit, its upstream kept.
        git(&repo, &["switch", "-q", "main"]);
        git(&repo, &["switch", "-q", "-c", "mine"]);
        commit(&repo, "m.txt", "m", "my work", 1_200_000_000);
        let tip = git_line(&repo, &["rev-parse", "mine"]);
        git(&repo, &["update-ref", "refs/remotes/upstream/mine", "main"]);
        git(&repo, &["update-ref", "refs/remotes/origin/mine", "there"]);
        git(&repo, &["remote", "add", "upstream", "."]);
        git(&repo, &["branch", "-q", "--set-upstream-to=upstream/mine", "mine"]);
        git(&repo, &["switch", "-q", "main"]);
        switch_branch(&repo, "origin/mine", true).unwrap();
        assert_eq!(current(&repo), "mine");
        assert_eq!(git_line(&repo, &["rev-parse", "mine"]), tip);
        assert_eq!(upstream(), "refs/remotes/upstream/mine");
    }

    #[test]
    fn a_branch_is_created_from_head_or_from_the_default() {
        let (_dir, repo) = scratch();
        git(&repo, &["switch", "-q", "-c", "side"]);
        commit(&repo, "side.txt", "s", "side", 1_100_000_000);
        create_branch(&repo, "from-head", None).unwrap();
        assert_eq!(current(&repo), "from-head");
        assert!(repo.join("side.txt").is_file());
        create_branch(&repo, "from-main", Some("main")).unwrap();
        assert_eq!(current(&repo), "from-main");
        assert!(!repo.join("side.txt").exists());
        assert_eq!(git_line(&repo, &["config", "branch.from-main.merge"]), "");
        for bad in ["", "-f", "--discard-changes", "a..b", "HEAD", "x y", "@{-1}"] {
            assert!(create_branch(&repo, bad, None).is_err(), "{bad}");
        }
        assert!(create_branch(&repo, "side", None).is_err(), "already there");
        assert!(create_branch(&repo, "y", Some("nothing")).is_err());
        assert_eq!(current(&repo), "from-main");
    }

    #[test]
    fn delete_refuses_unmerged_work_until_forced_and_never_reads_a_name_as_an_option() {
        let (_dir, repo) = scratch();
        git(&repo, &["branch", "merged"]);
        git(&repo, &["switch", "-q", "-c", "work"]);
        commit(&repo, "w.txt", "w", "work", 1_100_000_000);
        git(&repo, &["switch", "-q", "main"]);
        delete_branch(&repo, "merged", false).unwrap();
        assert_eq!(delete_branch(&repo, "work", false), Err(DeleteError::NotMerged));
        assert!(ref_exists(&repo, "refs/heads/work"));
        delete_branch(&repo, "work", true).unwrap();
        assert!(!ref_exists(&repo, "refs/heads/work"));
        assert!(matches!(
            delete_branch(&repo, "main", true),
            Err(DeleteError::Failed(_))
        ));
        // A ref that looks like an option (only plumbing can make one).
        git(&repo, &["update-ref", "refs/heads/-D", "main"]);
        assert!(delete_branch(&repo, "-D", false).is_err());
        assert!(switch_branch(&repo, "-D", false).is_err());
        assert_eq!(current(&repo), "main");
    }

    #[test]
    fn a_new_repository_lists_every_file_of_a_new_folder() {
        let dir = athena_testdir::tempdir().unwrap();
        let repo = dir.path();
        assert!(git(repo, &["init", "-q", "-b", "main"]).0);
        std::fs::create_dir_all(repo.join("new/deep")).unwrap();
        for file in ["a.txt", "new/b.txt", "new/deep/c.txt", "new/skipped.log"] {
            std::fs::write(repo.join(file), "one\ntwo").unwrap();
        }
        std::fs::write(repo.join(".git/info/exclude"), "*.log\n").unwrap();
        // The same from a folder inside.
        for cwd in [repo.to_path_buf(), repo.join("new")] {
            let status = repo_status(&cwd).unwrap();
            assert_eq!(status.branch.as_deref(), Some("main"));
            let paths: Vec<&str> = status.files.iter().map(|f| f.path.as_str()).collect();
            assert_eq!(paths, ["a.txt", "new/b.txt", "new/deep/c.txt"]);
            assert!(status.files.iter().all(|f| f.untracked && f.unstaged && !f.staged));
        }
    }
}
