//! Checking for a newer Athena, downloading its installer and starting it (CP10.6). Nothing here
//! runs by itself: Settings ▸ About calls [`Updater::check`] when the user presses "Check for
//! updates", [`Updater::download`] on "Download" and [`install`] on "Install and restart" (after
//! a second question). No timer, no check at start.
//!
//! What the check trusts, and what it does not:
//!
//! - One repository ([`REPO`]) and one question, its `releases/latest`, over HTTPS (the base URL
//!   is injectable for tests, which may use plain `http://` only for a loopback address). The
//!   repository is public: the call needs no sign-in and sends nothing about the user (a generic
//!   `User-Agent`, no key, no id).
//! - The installer and its SHA-256 file are found by name in the release (`Athena_<version>_
//!   x64-setup.exe` and that name plus `.sha256`, the names `scripts/release.ps1` publishes) and
//!   their download addresses must lie under the repository's own release path
//!   (`<downloads>/<REPO>/releases/download/`); redirects (GitHub serves the file from its CDN)
//!   must stay on HTTPS. A release without them is an error, not "up to date".
//! - The hash proves that the file is the one the release publishes, not who built it: the
//!   installers are not signed (the user's decision, Q7). A mismatch deletes the file.
//!
//! Where it lands: `<data folder>\updates\`. A download is written to `<name>.part`, hashed as it
//! arrives, and only renamed to its final name (and a `<name>.sha256` kept beside it, which
//! [`install`] checks again) when the hash matches; any failure removes the `.part` file, and the
//! folder when it is then empty, so a failed download leaves nothing behind. The data folder's
//! other files (threads, settings, keys) are never touched by an update; the installer does not
//! touch them either (`installer/athena.nsi`).
//!
//! - [`install`] hashes the installer again through a handle that lets nobody write, rename or
//!   delete the file, and keeps that handle until the installer has started, so the bytes checked
//!   are the bytes run (no swap between the check and the start).
//!
//! Heavy work: the network and file IO are async (tokio's `fs` and reqwest's streams); [`install`]
//! reads the file once to check its hash again and starts the installer, so it blocks: call it
//! from `spawn_blocking` (ground rule 5).

use std::fmt;
use std::path::{Path, PathBuf};

use futures::StreamExt;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

/// The one repository an update comes from.
pub const REPO: &str = "alexandroslessis/athena";
/// GitHub's API.
pub const API: &str = "https://api.github.com";
/// Where release files are served from.
pub const DOWNLOADS: &str = "https://github.com";
/// The folder inside the data folder.
pub const UPDATES_DIR: &str = "updates";
/// An installer is never larger than this (the real one is tens of megabytes).
const MAX_INSTALLER: u64 = 1 << 30;
/// A SHA-256 file is one short line.
const MAX_CHECKSUM: usize = 4096;

/// Why an update step did not work. `Display` is the text the user sees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    /// GitHub could not be reached or answered with an error (the text says which, for the user).
    Network(String),
    /// The answer was not a release this app understands.
    BadRelease(String),
    /// The release has no installer or no SHA-256 file under the expected name.
    MissingAsset(String),
    /// The file's SHA-256 is not the published one (the file was deleted).
    BadHash { expected: String, found: String },
    /// A file could not be written, read or started.
    Io(String),
    /// An address outside the repository's release path or not HTTPS.
    Refused(String),
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network(why) => write!(f, "{why}"),
            Self::BadRelease(why) => write!(f, "The latest release could not be read: {why}"),
            Self::MissingAsset(name) => {
                write!(f, "The latest release has no {name}, so Athena cannot install it.")
            }
            Self::BadHash { .. } => f.write_str(
                "The downloaded installer does not match the release's SHA-256 file, so it was deleted.",
            ),
            Self::Io(why) => write!(f, "{why}"),
            Self::Refused(why) => write!(f, "Refused: {why}"),
        }
    }
}

impl std::error::Error for UpdateError {}

/// A file of a release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: Option<u64>,
}

/// A release that is newer than the running version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// `x.y.z`, without the `v` of the tag.
    pub version: String,
    /// The release notes (Markdown), as written on GitHub.
    pub notes: String,
    /// The release's page.
    pub page: String,
    pub installer: Asset,
    pub checksum: Asset,
}

/// What a check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    /// A newer release.
    Newer(Release),
    /// The latest release is the running version.
    Same(String),
    /// The running version is newer than the latest release (a build from the repository).
    Older { latest: String },
}

/// A downloaded, verified installer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Downloaded {
    pub version: String,
    pub path: PathBuf,
    pub sha256: String,
}

/// `x.y.z` as numbers; `None` for anything else (a pre-release tag, a word).
pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let text = text.trim().trim_start_matches(['v', 'V']);
    let mut parts = text.split('.');
    let mut next = || -> Option<u64> {
        let part = parts.next()?;
        (!part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())).then(|| part.parse().ok())?
    };
    let version = (next()?, next()?, next()?);
    parts.next().is_none().then_some(version)
}

/// The installer's file name for `version` (what `scripts/release.ps1` publishes).
pub fn installer_name(version: &str) -> String {
    format!("Athena_{version}_x64-setup.exe")
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: Option<u64>,
}

/// Asks GitHub about releases and downloads from them.
#[derive(Clone)]
pub struct Updater {
    api: String,
    downloads: String,
    /// Plain `http://` to a loopback address: only [`Updater::with_test_server`].
    allow_loopback_http: bool,
    client: reqwest::Client,
}

impl Default for Updater {
    fn default() -> Self {
        Self::new()
    }
}

impl Updater {
    /// The real GitHub.
    pub fn new() -> Self {
        Self::build(API.into(), DOWNLOADS.into(), false)
    }

    /// A stand-in for GitHub at `base` (a wiremock server on `http://127.0.0.1:port`): the API and
    /// the downloads both come from it. Only a loopback address is accepted, so a test cannot be
    /// pointed at the network by mistake. Test builds only: a release build has no way to plain
    /// `http://` (no setting, no environment variable).
    #[cfg(test)]
    pub fn with_test_server(base: &str) -> Result<Self, UpdateError> {
        let base = base.trim_end_matches('/');
        let host = base
            .strip_prefix("http://")
            .and_then(|rest| rest.split(['/', ':']).next())
            .unwrap_or_default();
        if host != "127.0.0.1" && host != "localhost" && host != "[::1]" {
            return Err(UpdateError::Refused("a test server must be on a loopback address".into()));
        }
        Ok(Self::build(base.into(), base.into(), true))
    }

    fn build(api: String, downloads: String, allow_loopback_http: bool) -> Self {
        let policy = reqwest::redirect::Policy::custom(move |attempt| {
            let scheme = attempt.url().scheme();
            if attempt.previous().len() >= 5 {
                attempt.error("too many redirects")
            } else if scheme == "https" || (allow_loopback_http && scheme == "http") {
                attempt.follow()
            } else {
                attempt.error("a redirect left HTTPS")
            }
        });
        let client = reqwest::Client::builder()
            .redirect(policy)
            .user_agent("athena-update-check")
            .connect_timeout(std::time::Duration::from_secs(15))
            // A download that stalls fails instead of showing "Downloading…" for ever.
            .read_timeout(std::time::Duration::from_secs(60))
            .build()
            .unwrap_or_default();
        Self { api, downloads, allow_loopback_http, client }
    }

    fn scheme_ok(&self, url: &str) -> bool {
        url.starts_with("https://") || (self.allow_loopback_http && url.starts_with("http://"))
    }

    /// The release path every download address must start with.
    fn download_prefix(&self) -> String {
        format!("{}/{REPO}/releases/download/", self.downloads)
    }

    /// Asks for the latest release and compares its tag with `current` (`x.y.z`).
    pub async fn check(&self, current: &str) -> Result<Check, UpdateError> {
        let running = parse_version(current)
            .ok_or_else(|| UpdateError::BadRelease(format!("this app's version {current:?} is not x.y.z")))?;
        let url = format!("{}/repos/{REPO}/releases/latest", self.api);
        if !self.scheme_ok(&url) {
            return Err(UpdateError::Refused("the release address is not HTTPS".into()));
        }
        let response = self
            .client
            .get(&url)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .timeout(std::time::Duration::from_secs(30))
            .send()
            .await
            .map_err(unreachable)?;
        let status = response.status();
        if !status.is_success() {
            return Err(refused_by_github(status, "latest release"));
        }
        let bytes = response
            .bytes()
            .await
            .map_err(unreachable)?;
        if bytes.len() > 4 << 20 {
            return Err(UpdateError::BadRelease("the answer is too large".into()));
        }
        let api: ApiRelease =
            serde_json::from_slice(&bytes).map_err(|e| UpdateError::BadRelease(e.to_string()))?;
        if api.draft || api.prerelease {
            return Err(UpdateError::BadRelease("the latest release is a draft or pre-release".into()));
        }
        let latest = parse_version(&api.tag_name).ok_or_else(|| {
            UpdateError::BadRelease(format!("the tag {:?} is not x.y.z", api.tag_name))
        })?;
        let version = format!("{}.{}.{}", latest.0, latest.1, latest.2);
        if latest == running {
            return Ok(Check::Same(version));
        }
        if latest < running {
            return Ok(Check::Older { latest: version });
        }
        let installer = self.asset(&api, &installer_name(&version))?;
        let checksum = self.asset(&api, &format!("{}.sha256", installer_name(&version)))?;
        Ok(Check::Newer(Release {
            version,
            notes: api.body.unwrap_or_default().trim().to_string(),
            page: api.html_url.unwrap_or_default(),
            installer,
            checksum,
        }))
    }

    fn asset(&self, api: &ApiRelease, name: &str) -> Result<Asset, UpdateError> {
        let found = api
            .assets
            .iter()
            .find(|a| a.name == name)
            .ok_or_else(|| UpdateError::MissingAsset(name.to_string()))?;
        let url = &found.browser_download_url;
        self.release_address(url, name)?;
        Ok(Asset { name: name.to_string(), url: url.clone(), size: found.size })
    }

    /// `url` must be `<downloads>/<REPO>/releases/download/<tag>/<name>` over HTTPS, the tag a
    /// plain word (letters, digits, `.`, `-`, `_`; not `.` or `..`, no `%`-escapes, which a URL
    /// parser would turn back into `..`), nothing after the name (no query, no fragment). Where a
    /// redirect then goes is GitHub's: the first address is always GitHub's own.
    fn release_address(&self, url: &str, name: &str) -> Result<(), UpdateError> {
        if !self.scheme_ok(url) {
            return Err(UpdateError::Refused(format!("{name} is not offered over HTTPS")));
        }
        let rest = url
            .strip_prefix(&self.download_prefix())
            .ok_or_else(|| UpdateError::Refused(format!("{name} is not from {REPO}'s releases")))?;
        let tag_ok = |tag: &str| {
            !tag.is_empty()
                && tag.bytes().any(|b| b != b'.')
                && tag.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        };
        match rest.split_once('/') {
            Some((tag, file)) if tag_ok(tag) && file == name => Ok(()),
            _ => Err(UpdateError::Refused(format!("{name} has an unexpected address"))),
        }
    }

    /// Downloads `release`'s installer into `<data_dir>\updates\` and checks it against the
    /// release's SHA-256 file. `progress(done, total)` is called as bytes arrive. On any failure
    /// nothing is left behind.
    pub async fn download(
        &self,
        release: &Release,
        data_dir: &Path,
        progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
    ) -> Result<Downloaded, UpdateError> {
        let dir = data_dir.join(UPDATES_DIR);
        let existed = dir.is_dir();
        let result = self.download_into(release, &dir, progress).await;
        if result.is_err() && !existed {
            // A folder this call made, now empty: gone (`remove_dir` refuses a non-empty one).
            let _ = tokio::fs::remove_dir(&dir).await;
        }
        result
    }

    async fn download_into(
        &self,
        release: &Release,
        dir: &Path,
        progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
    ) -> Result<Downloaded, UpdateError> {
        // `Release` is a plain struct a caller could have built: the same checks as `check` made.
        let canonical = parse_version(&release.version).map(|(a, b, c)| format!("{a}.{b}.{c}"));
        if canonical.as_deref() != Some(release.version.as_str())
            || release.installer.name != installer_name(&release.version)
            || release.checksum.name != format!("{}.sha256", release.installer.name)
        {
            return Err(UpdateError::Refused("the installer's name is not Athena_<version>_x64-setup.exe".into()));
        }
        for asset in [&release.installer, &release.checksum] {
            self.release_address(&asset.url, &asset.name)?;
        }
        let expected = self.expected_hash(release).await?;
        tokio::fs::create_dir_all(dir).await.map_err(io("create the updates folder"))?;
        sweep(dir).await;

        let name = &release.installer.name;
        let part = dir.join(format!("{name}.part"));
        let done = dir.join(name);
        let outcome = self.fetch(&release.installer, &part, progress).await;
        let found = match outcome {
            Ok(found) => found,
            Err(error) => {
                let _ = tokio::fs::remove_file(&part).await;
                return Err(error);
            }
        };
        if found != expected {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(UpdateError::BadHash { expected, found });
        }
        if let Err(error) = tokio::fs::rename(&part, &done).await {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(io("finish the download")(error));
        }
        let sidecar = dir.join(format!("{name}.sha256"));
        if let Err(error) = tokio::fs::write(&sidecar, format!("{expected}  {name}\n")).await {
            let _ = tokio::fs::remove_file(&done).await;
            return Err(io("finish the download")(error));
        }
        Ok(Downloaded { version: release.version.clone(), path: done, sha256: expected })
    }

    /// The release's SHA-256 file read: `<64 hex>  <name>`, as `release.ps1` writes it.
    async fn expected_hash(&self, release: &Release) -> Result<String, UpdateError> {
        let response = self
            .client
            .get(&release.checksum.url)
            .timeout(std::time::Duration::from_secs(30))
            .send()
            .await
            .map_err(unreachable)?;
        if !response.status().is_success() {
            return Err(refused_by_github(response.status(), "SHA-256 file for this release"));
        }
        let bytes = response
            .bytes()
            .await
            .map_err(unreachable)?;
        if bytes.len() > MAX_CHECKSUM {
            return Err(UpdateError::BadRelease("the SHA-256 file is too large".into()));
        }
        let text = String::from_utf8_lossy(&bytes);
        let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or_default();
        let mut words = line.split_whitespace();
        let hash = words.next().unwrap_or_default().to_ascii_lowercase();
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(UpdateError::BadRelease("the SHA-256 file does not hold a SHA-256".into()));
        }
        // The name, when the file gives one, must be the installer's (`*name` marks binary mode).
        if let Some(named) = words.next() {
            if named.trim_start_matches('*') != release.installer.name {
                return Err(UpdateError::BadRelease("the SHA-256 file is for another file".into()));
            }
        }
        Ok(hash)
    }

    /// Streams `asset` into `path`, returning the SHA-256 of what arrived (lower-case hex).
    async fn fetch(
        &self,
        asset: &Asset,
        path: &Path,
        progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
    ) -> Result<String, UpdateError> {
        let response = self
            .client
            .get(&asset.url)
            .send()
            .await
            .map_err(unreachable)?;
        if !response.status().is_success() {
            return Err(refused_by_github(response.status(), "installer for this release"));
        }
        let total = response.content_length().or(asset.size);
        if total.is_some_and(|t| t > MAX_INSTALLER) {
            return Err(UpdateError::BadRelease("the installer is larger than expected".into()));
        }
        let mut file = tokio::fs::File::create(path).await.map_err(io("start the download"))?;
        let mut hasher = Sha256::new();
        let mut done = 0u64;
        let mut stream = response.bytes_stream();
        progress(0, total);
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(unreachable)?;
            done += chunk.len() as u64;
            if done > MAX_INSTALLER {
                return Err(UpdateError::BadRelease("the installer is larger than expected".into()));
            }
            hasher.update(&chunk);
            file.write_all(&chunk).await.map_err(io("write the download"))?;
            progress(done, total);
        }
        file.flush().await.map_err(io("write the download"))?;
        drop(file);
        if let Some(total) = response_len_check(total, done) {
            return Err(UpdateError::Network(total));
        }
        Ok(hex(&hasher.finalize()))
    }
}

/// A request that did not get an answer (offline, DNS, TLS, a timeout), for the user: reqwest's
/// own text ("error sending request") with its causes, without the address.
fn unreachable(error: reqwest::Error) -> UpdateError {
    let error = error.without_url();
    let mut text = error.to_string();
    let mut next = std::error::Error::source(&error);
    while let Some(why) = next {
        let why_text = why.to_string();
        if !text.contains(&why_text) && text.len() < 400 {
            text.push_str(": ");
            text.push_str(&why_text);
        }
        next = why.source();
    }
    UpdateError::Network(format!("Could not reach GitHub: {text}"))
}

/// An answer that is not a success, for the user: what a 404 or a rate limit means here.
fn refused_by_github(status: reqwest::StatusCode, what: &str) -> UpdateError {
    let text = match status.as_u16() {
        404 => format!("GitHub has no {what} (404): no release has been published yet, or it was taken down."),
        403 | 429 => format!(
            "GitHub turned the request away ({status}), most likely its hourly limit for requests without sign-in. Try again later."
        ),
        _ => format!("GitHub answered {status} for {what}."),
    };
    UpdateError::Network(text)
}

/// A short read: fewer bytes than the server announced.
fn response_len_check(total: Option<u64>, done: u64) -> Option<String> {
    total
        .filter(|t| *t != done)
        .map(|t| format!("The download stopped at {done} of {t} bytes. Try again."))
}

fn io(what: &'static str) -> impl Fn(std::io::Error) -> UpdateError {
    move |error| UpdateError::Io(format!("Could not {what}: {error}"))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::with_capacity(64), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// Removes an earlier download's files from the updates folder (the ones this module writes, by
/// name; anything else a user put there stays).
async fn sweep(dir: &Path) {
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        if ours(&entry.file_name().to_string_lossy()) {
            let _ = tokio::fs::remove_file(entry.path()).await;
        }
    }
}

/// Whether a file name in the updates folder is one this module makes.
fn ours(name: &str) -> bool {
    let base = name
        .strip_suffix(".part")
        .or_else(|| name.strip_suffix(".sha256"))
        .unwrap_or(name);
    base.strip_prefix("Athena_")
        .and_then(|rest| rest.strip_suffix("_x64-setup.exe"))
        .is_some_and(|version| parse_version(version).is_some())
}

/// The installer in `path` checked again and started; the caller closes Athena right after. The
/// path must be a file this module downloaded (`<data folder>\updates\Athena_<x.y.z>_x64-setup.exe`
/// with its `.sha256` beside it), and its SHA-256 must still be the recorded one. The installer is
/// started with `/UPDATE` (it skips its welcome, components and folder pages, and waits for this
/// app to exit before replacing files: `installer/athena.nsi`). Blocks.
pub fn install(path: &Path, data_dir: &Path) -> Result<(), UpdateError> {
    let updates = data_dir.join(UPDATES_DIR);
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let inside = path.parent().is_some_and(|p| same_dir(p, &updates));
    if !inside || !ours(&name) || name.ends_with(".part") || name.ends_with(".sha256") {
        return Err(UpdateError::Refused("that is not a downloaded Athena installer".into()));
    }
    let sidecar = updates.join(format!("{name}.sha256"));
    let recorded = std::fs::read_to_string(&sidecar)
        .map_err(|_| UpdateError::Refused("the installer's SHA-256 record is missing".into()))?;
    let recorded = recorded.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
    // The file is opened so that nothing can write to, replace or delete it until the installer
    // has started (Windows maps a running program's file, so after that it cannot change either):
    // the bytes hashed are the bytes run.
    let mut file = open_locked(path)?;
    let found = hash_reader(&mut file)?;
    if recorded != found {
        drop(file);
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(&sidecar);
        return Err(UpdateError::BadHash { expected: recorded, found });
    }
    let started = start(path);
    drop(file);
    started
}

/// `path` opened for reading, others allowed to read it but not to write, rename or delete it.
#[cfg(windows)]
fn open_locked(path: &Path) -> Result<std::fs::File, UpdateError> {
    use std::os::windows::fs::OpenOptionsExt as _;
    const FILE_SHARE_READ: u32 = 0x1;
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .map_err(io("read the installer"))
}

#[cfg(not(windows))]
fn open_locked(path: &Path) -> Result<std::fs::File, UpdateError> {
    std::fs::File::open(path).map_err(io("read the installer"))
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// The SHA-256 of a file, lower-case hex. Blocks.
pub fn hash_file(path: &Path) -> Result<String, UpdateError> {
    let mut file = std::fs::File::open(path).map_err(io("read the installer"))?;
    hash_reader(&mut file)
}

fn hash_reader(file: &mut impl std::io::Read) -> Result<String, UpdateError> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 16];
    loop {
        let n = file.read(&mut buffer).map_err(io("read the installer"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

#[cfg(windows)]
fn start(path: &Path) -> Result<(), UpdateError> {
    use std::os::windows::process::CommandExt as _;
    // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP: the installer outlives this app.
    const FLAGS: u32 = 0x0000_0008 | 0x0000_0200;
    std::process::Command::new(path)
        .arg("/UPDATE")
        .creation_flags(FLAGS)
        .spawn()
        .map(|_| ())
        .map_err(io("start the installer"))
}

#[cfg(not(windows))]
fn start(_path: &Path) -> Result<(), UpdateError> {
    Err(UpdateError::Io("Installing an update is for Windows.".into()))
}

/// Deletes every download in the updates folder (the ones this module made). Blocks. Used by
/// tests and by the live check; the app leaves a finished download there until the next one.
pub fn clear(data_dir: &Path) {
    let dir = data_dir.join(UPDATES_DIR);
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            if ours(&entry.file_name().to_string_lossy()) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    let _ = std::fs::remove_dir(&dir);
}

#[cfg(test)]
mod tests;
