//! The update check against a wiremock GitHub: newer, same, older, a missing asset, a bad hash, a
//! failed download, an address outside the repository, and `install`'s refusals. The installer is
//! never started here (see `scripts/perf/installer-update-check.ps1` for the real one).

use std::sync::Mutex;

use athena_testdir::tempdir;
use serde_json::json;
use sha2::{Digest, Sha256};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;

const BODY: &[u8] = b"MZ pretend installer bytes, long enough to arrive in more than one piece";

fn sha(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn release_json(server: &MockServer, tag: &str, with_installer: bool, with_sha: bool) -> serde_json::Value {
    let version = tag.trim_start_matches('v');
    let name = installer_name(version);
    let base = server.uri();
    let mut assets = Vec::new();
    if with_installer {
        assets.push(json!({
            "name": name,
            "browser_download_url": format!("{base}/{REPO}/releases/download/{tag}/{name}"),
            "size": BODY.len(),
        }));
    }
    if with_sha {
        assets.push(json!({
            "name": format!("{name}.sha256"),
            "browser_download_url": format!("{base}/{REPO}/releases/download/{tag}/{name}.sha256"),
            "size": 100,
        }));
    }
    json!({"tag_name": tag, "body": "## 0.9.9\n\nNotes.", "html_url": "https://example.test/r",
           "draft": false, "prerelease": false, "assets": assets})
}

async fn latest(server: &MockServer, body: serde_json::Value) {
    Mock::given(method("GET"))
        .and(path(format!("/repos/{REPO}/releases/latest")))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

async fn files(server: &MockServer, tag: &str, installer: &[u8], published_hash: &str) {
    let name = installer_name(tag.trim_start_matches('v'));
    Mock::given(method("GET"))
        .and(path(format!("/{REPO}/releases/download/{tag}/{name}")))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(installer.to_vec()))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/{REPO}/releases/download/{tag}/{name}.sha256")))
        .respond_with(ResponseTemplate::new(200).set_body_string(format!("{published_hash}  {name}\n")))
        .mount(server)
        .await;
}

fn updater(server: &MockServer) -> Updater {
    Updater::with_test_server(&server.uri()).unwrap()
}

async fn newer(server: &MockServer, current: &str) -> Release {
    match updater(server).check(current).await.unwrap() {
        Check::Newer(release) => release,
        other => panic!("expected a newer release, got {other:?}"),
    }
}

#[test]
fn versions_compare_as_numbers() {
    assert_eq!(parse_version("v0.5.10"), Some((0, 5, 10)));
    assert!(parse_version("0.5.10") > parse_version("0.5.9"));
    for bad in ["", "0.5", "0.5.6-rc1", "1.2.3.4", "a.b.c", "0.5.x", "v"] {
        assert_eq!(parse_version(bad), None, "{bad:?}");
    }
}

#[test]
fn the_real_updater_asks_github_over_https_and_a_test_server_must_be_loopback() {
    assert!(API.starts_with("https://") && DOWNLOADS.starts_with("https://"));
    assert!(Updater::with_test_server("http://127.0.0.1:1234").is_ok());
    assert!(Updater::with_test_server("http://example.com").is_err());
    assert!(Updater::with_test_server("https://127.0.0.1").is_err());
}

#[tokio::test]
async fn a_newer_release_comes_with_its_notes_and_files() {
    let server = MockServer::start().await;
    latest(&server, release_json(&server, "v0.9.9", true, true)).await;
    let release = newer(&server, "0.5.6").await;
    assert_eq!(release.version, "0.9.9");
    assert!(release.notes.starts_with("## 0.9.9"));
    assert_eq!(release.installer.name, "Athena_0.9.9_x64-setup.exe");
    assert_eq!(release.checksum.name, "Athena_0.9.9_x64-setup.exe.sha256");
    assert_eq!(release.installer.size, Some(BODY.len() as u64));
}

#[tokio::test]
async fn the_same_version_is_up_to_date_and_an_older_release_is_not_an_update() {
    let server = MockServer::start().await;
    latest(&server, release_json(&server, "v0.5.6", true, true)).await;
    assert_eq!(updater(&server).check("0.5.6").await.unwrap(), Check::Same("0.5.6".into()));
    assert_eq!(
        updater(&server).check("0.6.0").await.unwrap(),
        Check::Older { latest: "0.5.6".into() }
    );
    // Same and older need no files: a release without them is fine for those answers.
    let bare = MockServer::start().await;
    latest(&bare, release_json(&bare, "v0.5.6", false, false)).await;
    assert!(matches!(updater(&bare).check("0.5.6").await, Ok(Check::Same(_))));
}

#[tokio::test]
async fn a_newer_release_without_its_installer_or_hash_is_an_error() {
    for (installer, sha_file, missing) in [
        (false, true, "Athena_0.9.9_x64-setup.exe"),
        (true, false, "Athena_0.9.9_x64-setup.exe.sha256"),
    ] {
        let server = MockServer::start().await;
        latest(&server, release_json(&server, "v0.9.9", installer, sha_file)).await;
        let error = updater(&server).check("0.5.6").await.unwrap_err();
        assert_eq!(error, UpdateError::MissingAsset(missing.into()));
        assert!(error.to_string().contains(missing));
    }
}

#[tokio::test]
async fn a_bad_answer_is_an_error_with_a_reason() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(403))
        .mount(&server)
        .await;
    assert!(matches!(updater(&server).check("0.5.6").await, Err(UpdateError::Network(_))));

    let junk = MockServer::start().await;
    latest(&junk, json!({"tag_name": "nightly", "assets": []})).await;
    assert!(matches!(updater(&junk).check("0.5.6").await, Err(UpdateError::BadRelease(_))));

    let draft = MockServer::start().await;
    let mut body = release_json(&draft, "v0.9.9", true, true);
    body["prerelease"] = json!(true);
    latest(&draft, body).await;
    assert!(matches!(updater(&draft).check("0.5.6").await, Err(UpdateError::BadRelease(_))));

    // Nothing listening at all.
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let dead = Updater::with_test_server(&format!("http://127.0.0.1:{port}")).unwrap();
    assert!(matches!(dead.check("0.5.6").await, Err(UpdateError::Network(_))));
}

#[tokio::test]
async fn a_download_address_outside_the_repository_is_refused() {
    let server = MockServer::start().await;
    let mut body = release_json(&server, "v0.9.9", true, true);
    body["assets"][0]["browser_download_url"] = json!(format!(
        "{}/someone-else/athena/releases/download/v0.9.9/Athena_0.9.9_x64-setup.exe",
        server.uri()
    ));
    latest(&server, body).await;
    assert!(matches!(updater(&server).check("0.5.6").await, Err(UpdateError::Refused(_))));

    // Plain http is refused by the real updater (the test server's http is the exception).
    let real = Updater::new();
    let api: ApiRelease = serde_json::from_value(json!({
        "tag_name": "v0.9.9",
        "assets": [{"name": "Athena_0.9.9_x64-setup.exe",
                    "browser_download_url": format!("http://github.com/{REPO}/releases/download/v0.9.9/Athena_0.9.9_x64-setup.exe")}]
    }))
    .unwrap();
    assert!(matches!(real.asset(&api, "Athena_0.9.9_x64-setup.exe"), Err(UpdateError::Refused(_))));
    let good: ApiRelease = serde_json::from_value(json!({
        "tag_name": "v0.9.9",
        "assets": [{"name": "Athena_0.9.9_x64-setup.exe",
                    "browser_download_url": format!("https://github.com/{REPO}/releases/download/v0.9.9/Athena_0.9.9_x64-setup.exe")}]
    }))
    .unwrap();
    assert!(real.asset(&good, "Athena_0.9.9_x64-setup.exe").is_ok());
}

#[tokio::test]
async fn a_download_is_checked_and_kept_with_its_hash() {
    let server = MockServer::start().await;
    latest(&server, release_json(&server, "v0.9.9", true, true)).await;
    files(&server, "v0.9.9", BODY, &sha(BODY)).await;
    let release = newer(&server, "0.5.6").await;
    let home = tempdir().unwrap();

    let seen = Mutex::new(Vec::new());
    let got = updater(&server)
        .download(&release, home.path(), &|done, total| seen.lock().unwrap().push((done, total)))
        .await
        .unwrap();

    assert_eq!(got.path, home.path().join("updates").join("Athena_0.9.9_x64-setup.exe"));
    assert_eq!(std::fs::read(&got.path).unwrap(), BODY);
    assert_eq!(got.sha256, sha(BODY));
    let seen = seen.into_inner().unwrap();
    assert_eq!(seen.first().unwrap().0, 0);
    assert_eq!(seen.last().unwrap().0, BODY.len() as u64);
    assert!(seen.windows(2).all(|w| w[0].0 <= w[1].0));
    // No `.part` is left; the record for `install` is.
    let mut names: Vec<String> = std::fs::read_dir(home.path().join("updates"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    assert_eq!(names, ["Athena_0.9.9_x64-setup.exe", "Athena_0.9.9_x64-setup.exe.sha256"]);
    // Nothing else of the data folder was made.
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 1);
    clear(home.path());
    assert!(!home.path().join("updates").exists());
}

#[tokio::test]
async fn a_hash_that_does_not_match_deletes_the_download() {
    let server = MockServer::start().await;
    latest(&server, release_json(&server, "v0.9.9", true, true)).await;
    files(&server, "v0.9.9", BODY, &sha(b"something else")).await;
    let release = newer(&server, "0.5.6").await;
    let home = tempdir().unwrap();

    let error = updater(&server).download(&release, home.path(), &|_, _| {}).await.unwrap_err();
    assert!(matches!(error, UpdateError::BadHash { .. }), "{error:?}");
    assert!(error.to_string().contains("deleted"));
    // Nothing: not the installer, not a `.part`, not even the folder.
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn a_failed_download_leaves_nothing_behind() {
    let server = MockServer::start().await;
    latest(&server, release_json(&server, "v0.9.9", true, true)).await;
    let name = installer_name("0.9.9");
    Mock::given(method("GET"))
        .and(path(format!("/{REPO}/releases/download/v0.9.9/{name}.sha256")))
        .respond_with(ResponseTemplate::new(200).set_body_string(format!("{}  {name}\n", sha(BODY))))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/{REPO}/releases/download/v0.9.9/{name}")))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    let release = newer(&server, "0.5.6").await;
    let home = tempdir().unwrap();
    let error = updater(&server).download(&release, home.path(), &|_, _| {}).await.unwrap_err();
    assert!(matches!(error, UpdateError::Network(_)), "{error:?}");
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);

    // A folder that was there before stays, and so does what the user put in it.
    std::fs::create_dir(home.path().join("updates")).unwrap();
    std::fs::write(home.path().join("updates").join("notes.txt"), "mine").unwrap();
    updater(&server).download(&release, home.path(), &|_, _| {}).await.unwrap_err();
    let left: Vec<_> = std::fs::read_dir(home.path().join("updates")).unwrap().collect();
    assert_eq!(left.len(), 1);
}

#[tokio::test]
async fn a_missing_hash_file_or_one_for_another_file_stops_before_the_download() {
    let server = MockServer::start().await;
    latest(&server, release_json(&server, "v0.9.9", true, true)).await;
    let name = installer_name("0.9.9");
    Mock::given(method("GET"))
        .and(path(format!("/{REPO}/releases/download/v0.9.9/{name}.sha256")))
        .respond_with(ResponseTemplate::new(200).set_body_string(format!("{}  Other.exe\n", sha(BODY))))
        .mount(&server)
        .await;
    let release = newer(&server, "0.5.6").await;
    let home = tempdir().unwrap();
    let error = updater(&server).download(&release, home.path(), &|_, _| {}).await.unwrap_err();
    assert!(matches!(error, UpdateError::BadRelease(_)), "{error:?}");
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn an_earlier_download_is_swept_when_a_new_one_starts() {
    let server = MockServer::start().await;
    latest(&server, release_json(&server, "v0.9.9", true, true)).await;
    files(&server, "v0.9.9", BODY, &sha(BODY)).await;
    let release = newer(&server, "0.5.6").await;
    let home = tempdir().unwrap();
    let dir = home.path().join("updates");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("Athena_0.5.5_x64-setup.exe"), "old").unwrap();
    std::fs::write(dir.join("Athena_0.5.5_x64-setup.exe.sha256"), "old").unwrap();
    std::fs::write(dir.join("Athena_0.9.0_x64-setup.exe.part"), "half").unwrap();
    std::fs::write(dir.join("keep.txt"), "user's").unwrap();
    updater(&server).download(&release, home.path(), &|_, _| {}).await.unwrap();
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    assert_eq!(names, ["Athena_0.9.9_x64-setup.exe", "Athena_0.9.9_x64-setup.exe.sha256", "keep.txt"]);
}

#[test]
fn install_only_starts_a_downloaded_installer_whose_hash_still_matches() {
    let home = tempdir().unwrap();
    let dir = home.path().join("updates");
    std::fs::create_dir(&dir).unwrap();
    // Outside the updates folder, or not an Athena installer's name: refused.
    let stray = home.path().join("Athena_0.9.9_x64-setup.exe");
    std::fs::write(&stray, BODY).unwrap();
    assert!(matches!(install(&stray, home.path()), Err(UpdateError::Refused(_))));
    let other = dir.join("calc.exe");
    std::fs::write(&other, BODY).unwrap();
    assert!(matches!(install(&other, home.path()), Err(UpdateError::Refused(_))));
    // Right place and name, no record of its hash: refused.
    let file = dir.join("Athena_0.9.9_x64-setup.exe");
    std::fs::write(&file, BODY).unwrap();
    assert!(matches!(install(&file, home.path()), Err(UpdateError::Refused(_))));
    // A record that no longer matches the file: refused and the file is removed.
    std::fs::write(dir.join("Athena_0.9.9_x64-setup.exe.sha256"), format!("{}  x\n", sha(b"other"))).unwrap();
    assert!(matches!(install(&file, home.path()), Err(UpdateError::BadHash { .. })));
    assert!(!file.exists());
    // `..` does not get out of the folder.
    let sneaky = dir.join("..").join("Athena_0.9.9_x64-setup.exe");
    assert!(matches!(install(&sneaky, home.path()), Err(UpdateError::Refused(_))));
}

/// The bytes checked are the bytes run: while `install` holds the file, nothing can write to it,
/// and a checked installer really starts with the file held (a copy of `whoami.exe` stands in).
#[cfg(windows)]
#[test]
fn install_holds_the_installer_so_it_cannot_be_swapped_and_still_starts_it() {
    let home = tempdir().unwrap();
    let dir = home.path().join("updates");
    std::fs::create_dir(&dir).unwrap();
    let file = dir.join("Athena_0.9.9_x64-setup.exe");
    let whoami = std::path::Path::new(&std::env::var("SystemRoot").unwrap()).join(r"System32\whoami.exe");
    std::fs::copy(&whoami, &file).unwrap();

    let held = open_locked(&file).unwrap();
    assert!(std::fs::OpenOptions::new().write(true).open(&file).is_err(), "no writer while held");
    assert!(std::fs::remove_file(&file).is_err(), "no delete while held");
    drop(held);

    let bytes = std::fs::read(&file).unwrap();
    std::fs::write(dir.join("Athena_0.9.9_x64-setup.exe.sha256"), format!("{}  x\n", sha(&bytes))).unwrap();
    install(&file, home.path()).unwrap();
    // Let the stand-in finish before the folder goes.
    std::thread::sleep(std::time::Duration::from_millis(500));
}

#[tokio::test]
async fn a_release_address_must_be_a_plain_tag_and_the_name_only() {
    let real = Updater::new();
    let base = format!("https://github.com/{REPO}/releases/download");
    let name = "Athena_0.9.9_x64-setup.exe";
    for bad in [
        format!("{base}/%2e%2e/{name}"),
        format!("{base}/../{name}"),
        format!("{base}/./{name}"),
        format!("{base}//{name}"),
        format!("{base}/v0.9.9/{name}?x=1"),
        format!("{base}/v0.9.9/{name}#x"),
        format!("{base}/v0.9.9/sub/{name}"),
        format!("{base}/v0.9.9/{name}.exe"),
        format!("https://github.com.evil.test/{REPO}/releases/download/v0.9.9/{name}"),
        format!("https://evil.test/{REPO}/releases/download/v0.9.9/{name}"),
    ] {
        assert!(matches!(real.release_address(&bad, name), Err(UpdateError::Refused(_))), "{bad}");
    }
    assert!(real.release_address(&format!("{base}/v0.9.9/{name}"), name).is_ok());

    // A `Release` built by hand goes through the same checks before anything is fetched.
    let server = MockServer::start().await;
    latest(&server, release_json(&server, "v0.9.9", true, true)).await;
    let mut release = newer(&server, "0.5.6").await;
    release.installer.url = format!("{}/someone-else/x/releases/download/v0.9.9/{name}", server.uri());
    let home = tempdir().unwrap();
    let error = updater(&server).download(&release, home.path(), &|_, _| {}).await.unwrap_err();
    assert!(matches!(error, UpdateError::Refused(_)), "{error:?}");
    let mut release = newer(&server, "0.5.6").await;
    release.version = "v0.9.9".into();
    let error = updater(&server).download(&release, home.path(), &|_, _| {}).await.unwrap_err();
    assert!(matches!(error, UpdateError::Refused(_)), "{error:?}");
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn a_missing_release_or_a_rate_limit_reads_as_such() {
    for (status, says) in [(404, "no release has been published"), (403, "Try again later"), (429, "Try again later")] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(status))
            .mount(&server)
            .await;
        let error = updater(&server).check("0.5.6").await.unwrap_err();
        assert!(error.to_string().contains(says), "{status}: {error}");
    }
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let dead = Updater::with_test_server(&format!("http://127.0.0.1:{port}")).unwrap();
    let error = dead.check("0.5.6").await.unwrap_err();
    assert!(error.to_string().starts_with("Could not reach GitHub: "), "{error}");
}

#[test]
fn the_files_this_module_makes_are_known_by_name() {
    assert!(ours("Athena_0.5.6_x64-setup.exe"));
    assert!(ours("Athena_0.5.6_x64-setup.exe.part"));
    assert!(ours("Athena_0.5.6_x64-setup.exe.sha256"));
    assert!(!ours("Athena_x_x64-setup.exe"));
    assert!(!ours("notes.txt"));
}
