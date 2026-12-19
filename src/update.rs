//! Checks GitHub Releases for a newer Bedub and installs its verified Windows setup.

use std::{
    fmt,
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use serde::Deserialize;
use sha2::{Digest, Sha256};
use ureq::Agent;

/// The GitHub Releases endpoint a release build checks.
pub const API_URL: &str = "https://api.github.com/repos/heyleydotdev/bedub/releases/latest";
/// How often a running release build checks again while no update is offered.
pub const CHECK_INTERVAL: Duration = Duration::from_secs(4 * 60 * 60);
/// The release asset listing the installer's SHA-256.
pub const CHECKSUMS_NAME: &str = "SHA256SUMS.txt";
/// The release asset suffix naming the Windows x64 setup.
const SETUP_SUFFIX: &str = "-windows-x64-setup.exe";
const USER_AGENT: &str = concat!("bedub/", env!("CARGO_PKG_VERSION"));
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const READ_TIMEOUT: Duration = Duration::from_secs(30);
const CHUNK_BYTES: usize = 64 * 1024;

/// Downloads and verifies an update installer; the app swaps in a fake in tests.
pub type DownloadFn = fn(&Release, &Path, &AtomicU64) -> Result<PathBuf, String>;
/// Starts a downloaded installer; the app swaps in a fake in tests.
pub type InstallFn = fn(&Path) -> Result<(), String>;

/// The numeric MAJOR.MINOR.PATCH of a release tag such as `v0.2.0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl Version {
    /// Parses an optional `v` followed by three numeric `MAJOR.MINOR.PATCH` parts, or `None`.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().strip_prefix('v').unwrap_or(text.trim());
        let mut parts = text.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next()?.parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
        })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// What the Update dialog shows while an update is prepared.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Ready,
    Downloading,
    Installing,
    Failed(String),
}

impl Phase {
    /// Whether the dialog's work is locked until the download settles.
    pub fn busy(&self) -> bool {
        matches!(self, Self::Downloading | Self::Installing)
    }
}

/// A newer stable Release with its installer and checksum assets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub notes: String,
    pub setup: Asset,
    pub checksums_url: String,
}

/// One file attached to a Release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub bytes: u64,
}

#[derive(Deserialize)]
struct ReleaseJson {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<AssetJson>,
}

#[derive(Deserialize)]
struct AssetJson {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// Fetches the latest GitHub Release and returns it only when it is a newer stable version.
pub fn check(api_url: &str, current_version: &str) -> Result<Option<Release>, String> {
    let current = Version::parse(current_version)
        .ok_or_else(|| format!("The app version {current_version} is not a version."))?;
    let agent = agent();
    let response = agent
        .get(api_url)
        .set("Accept", "application/vnd.github+json")
        .set("X-GitHub-Api-Version", "2022-11-28")
        .call()
        .map_err(|error| http_error(api_url, error))?;
    let text = response
        .into_string()
        .map_err(|error| format!("Could not read the release list: {error}"))?;
    newer_release(&text, current)
}

/// The Release described by GitHub's JSON when it is newer than `current`.
pub fn newer_release(json: &str, current: Version) -> Result<Option<Release>, String> {
    let release: ReleaseJson = serde_json::from_str(json)
        .map_err(|error| format!("GitHub returned an unreadable release: {error}"))?;
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let Some(version) = Version::parse(&release.tag_name) else {
        return Err(format!(
            "The release tag {} is not a version.",
            release.tag_name
        ));
    };
    if version <= current {
        return Ok(None);
    }
    let Some(setup) = release
        .assets
        .iter()
        .find(|asset| installer_file_name(&asset.name).is_ok())
    else {
        return Err(format!("Bedub {version} has no Windows setup installer."));
    };
    let Some(checksums) = release
        .assets
        .iter()
        .find(|asset| asset.name == CHECKSUMS_NAME)
    else {
        return Err(format!("Bedub {version} has no {CHECKSUMS_NAME}."));
    };
    Ok(Some(Release {
        version,
        notes: release.body,
        setup: Asset {
            name: setup.name.clone(),
            url: setup.browser_download_url.clone(),
            bytes: setup.size,
        },
        checksums_url: checksums.browser_download_url.clone(),
    }))
}

/// The SHA-256 listed for `name` in a `sha256sum`-style checksum file.
pub fn checksum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let mut fields = line.split_whitespace();
        let hash = fields.next()?;
        let file = fields.next()?.trim_start_matches('*');
        if file != name || hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        Some(hash.to_ascii_lowercase())
    })
}

/// Where update installers are downloaded before they run.
pub fn download_dir() -> PathBuf {
    std::env::temp_dir().join("bedub-update")
}

/// Downloads the Release's installer and verifies its size and SHA-256.
pub fn download(release: &Release, dir: &Path, progress: &AtomicU64) -> Result<PathBuf, String> {
    let name = installer_file_name(&release.setup.name)?;
    fs::create_dir_all(dir)
        .map_err(|error| format!("Could not create {}: {error}", dir.display()))?;
    let agent = agent();
    let expected = fetch_checksum(&agent, release)?;
    let path = dir.join(&name);
    let part = dir.join(format!("{name}.part"));
    progress.store(0, Ordering::Relaxed);

    if let Err(error) = fetch_to_part(&agent, release, &part, progress, &expected) {
        let _ = fs::remove_file(&part);
        return Err(error);
    }
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    fs::rename(&part, &path).map_err(|error| {
        let _ = fs::remove_file(&part);
        format!("Could not finish saving the update: {error}")
    })?;
    Ok(path)
}

fn installer_file_name(asset_name: &str) -> Result<String, String> {
    if asset_name.contains(['/', '\\']) || !asset_name.ends_with(SETUP_SUFFIX) {
        return Err(format!("Unexpected update asset name {asset_name}."));
    }
    Ok(asset_name.to_owned())
}

fn fetch_checksum(agent: &Agent, release: &Release) -> Result<String, String> {
    let response = agent
        .get(&release.checksums_url)
        .call()
        .map_err(|error| http_error(&release.checksums_url, error))?;
    let status = response.status();
    if status != 200 {
        return Err(format!("The checksum file request returned HTTP {status}."));
    }
    let sums = response
        .into_string()
        .map_err(|error| format!("Could not read the checksum file: {error}"))?;
    checksum_for(&sums, &release.setup.name).ok_or_else(|| {
        format!(
            "{CHECKSUMS_NAME} lists no checksum for {}.",
            release.setup.name
        )
    })
}

fn fetch_to_part(
    agent: &Agent,
    release: &Release,
    part: &Path,
    progress: &AtomicU64,
    expected: &str,
) -> Result<(), String> {
    let response = agent
        .get(&release.setup.url)
        .call()
        .map_err(|error| http_error(&release.setup.url, error))?;
    let status = response.status();
    if status != 200 {
        return Err(format!("The update download returned HTTP {status}."));
    }
    let mut reader = response.into_reader();
    let mut out = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(part)
        .map_err(|error| format!("Could not write the update: {error}"))?;
    let mut hasher = Sha256::new();
    let mut received: u64 = 0;
    let mut chunk = vec![0; CHUNK_BYTES];
    loop {
        let read = reader
            .read(&mut chunk)
            .map_err(|error| format!("The update download failed: {error}"))?;
        if read == 0 {
            break;
        }
        out.write_all(&chunk[..read])
            .map_err(|error| format!("Could not write the update: {error}"))?;
        hasher.update(&chunk[..read]);
        received += read as u64;
        progress.fetch_max(received, Ordering::Relaxed);
        if received > release.setup.bytes {
            return Err("The update download was larger than expected.".to_owned());
        }
    }
    out.sync_all()
        .map_err(|error| format!("Could not finish writing the update: {error}"))?;
    if received != release.setup.bytes {
        return Err(format!(
            "The update download stopped after {received} of {} bytes.",
            release.setup.bytes
        ));
    }
    let actual = format!("{:x}", hasher.finalize());
    if actual != expected {
        return Err(
            "The update installer did not match its checksum and was discarded.".to_owned(),
        );
    }
    Ok(())
}

fn agent() -> Agent {
    ureq::AgentBuilder::new()
        .user_agent(USER_AGENT)
        .timeout_connect(CONNECT_TIMEOUT)
        .timeout_read(READ_TIMEOUT)
        .build()
}

fn http_error(url: &str, error: ureq::Error) -> String {
    match error {
        ureq::Error::Status(code, _) => format!("The server returned HTTP {code} for {url}."),
        ureq::Error::Transport(error) => format!("The connection failed for {url}: {error}"),
    }
}

/// Runs a downloaded Inno Setup installer silently and asks it to relaunch Bedub.
pub fn launch_installer(path: &Path) -> Result<(), String> {
    Command::new(path)
        .args([
            "/VERYSILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            "/CLOSEAPPLICATIONS",
            "/RESTARTAPP=1",
        ])
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not start the update installer: {error}"))
}

/// Debug-only fake Update for checking the Update dialog visually.
#[cfg(debug_assertions)]
pub mod dev {
    use super::*;

    /// `BEDUB_FAKE_UPDATE`: `ready`, `fail` or `success`.
    pub const ENV: &str = "BEDUB_FAKE_UPDATE";

    /// A debug-only fake Update mode accepted from `BEDUB_FAKE_UPDATE`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Mode {
        Ready,
        Fail,
        Success,
    }

    impl Mode {
        /// Parses `ready`, `fail` or `success`; unset or unknown values are `None`.
        pub fn parse(value: Option<&str>) -> Option<Self> {
            match value? {
                "ready" => Some(Self::Ready),
                "fail" => Some(Self::Fail),
                "success" => Some(Self::Success),
                _ => None,
            }
        }

        fn release() -> Release {
            Release {
                version: Version::parse("9.9.9").expect("fake version parses"),
                notes: "### Added\n- Simulated update for visual testing.\n- Release notes render like a real Release."
                    .into(),
                setup: Asset {
                    name: "bedub-9.9.9-windows-x64-setup.exe".into(),
                    url: String::new(),
                    bytes: 10 * 1024 * 1024,
                },
                checksums_url: String::new(),
            }
        }
    }

    /// The fake newer Release, or `None` when the env var is unset or unknown.
    pub fn release() -> Option<Release> {
        Mode::parse(std::env::var(ENV).ok().as_deref()).map(|_| Mode::release())
    }

    /// Ticks fake progress for about a second, then fails for `fail` or succeeds.
    pub fn download(
        release: &Release,
        dir: &Path,
        progress: &AtomicU64,
    ) -> Result<PathBuf, String> {
        const STEPS: u64 = 10;
        progress.store(0, Ordering::Relaxed);
        for step in 1..=STEPS {
            std::thread::sleep(Duration::from_millis(100));
            progress.store(release.setup.bytes * step / STEPS, Ordering::Relaxed);
        }
        if matches!(
            Mode::parse(std::env::var(ENV).ok().as_deref()),
            Some(Mode::Fail)
        ) {
            return Err("The update download failed (simulated).".to_owned());
        }
        Ok(dir.join(&release.setup.name))
    }

    /// Reports success without launching anything.
    pub fn install(_: &Path) -> Result<(), String> {
        Ok(())
    }

    /// Keeps the fake update from quitting the app.
    pub fn quit(_: &mut gpui_kit::App) {}
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead, BufReader},
        net::{TcpListener, TcpStream},
        sync::atomic::AtomicU64,
        thread::{self, JoinHandle},
    };

    use super::*;

    fn release_json(version: &str, draft: bool, prerelease: bool, with_assets: bool) -> String {
        let assets = if with_assets {
            format!(
                r#", "assets": [
                    {{"name": "bedub-{version}-windows-x64-setup.exe", "browser_download_url": "https://example.test/setup.exe", "size": 123}},
                    {{"name": "SHA256SUMS.txt", "browser_download_url": "https://example.test/SHA256SUMS.txt", "size": 70}}
                ]"#
            )
        } else {
            String::new()
        };
        format!(
            r####"{{"tag_name": "v{version}", "body": "### Added\n- Updates", "draft": {draft}, "prerelease": {prerelease}{assets}}}"####
        )
    }

    #[test]
    fn versions_parse_and_order_numerically() {
        assert_eq!(
            Version::parse("v0.10.2"),
            Some(Version {
                major: 0,
                minor: 10,
                patch: 2
            })
        );
        assert_eq!(Version::parse("1.2"), None);
        assert_eq!(Version::parse("v1.2.3-beta"), None);
        assert!(Version::parse("0.10.0") > Version::parse("0.9.9"));
    }

    #[test]
    fn newer_release_returns_only_a_newer_stable_release_with_assets() {
        let current = Version::parse("0.1.0").unwrap();
        let newer = newer_release(&release_json("0.2.0", false, false, true), current)
            .unwrap()
            .expect("0.2.0 is newer");
        assert_eq!(newer.version, Version::parse("0.2.0").unwrap());
        assert_eq!(newer.notes, "### Added\n- Updates");
        assert_eq!(newer.setup.bytes, 123);
        assert_eq!(newer.setup.name, "bedub-0.2.0-windows-x64-setup.exe");

        assert_eq!(
            newer_release(&release_json("0.1.0", false, false, true), current).unwrap(),
            None
        );
        assert_eq!(
            newer_release(&release_json("0.2.0", true, false, true), current).unwrap(),
            None
        );
        assert_eq!(
            newer_release(&release_json("0.2.0", false, true, true), current).unwrap(),
            None
        );
        assert!(
            newer_release(&release_json("0.2.0", false, false, false), current).is_err(),
            "a release without installer assets is not installable"
        );
    }

    #[test]
    fn checksum_lookup_finds_the_named_file_only() {
        let name = "bedub-0.2.0-windows-x64-setup.exe";
        let hash = "AB".repeat(32).to_ascii_lowercase();
        let sums = format!(
            "{}  other.exe\n{} *{name}\n",
            "0".repeat(64),
            hash.to_ascii_uppercase()
        );
        assert_eq!(checksum_for(&sums, name), Some(hash));
        assert_eq!(checksum_for(&sums, "missing.exe"), None);
        assert_eq!(checksum_for("not a checksum line", name), None);
    }

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "bedub-update-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Serves named routes with status codes over HTTP for a fixed number of requests.
    fn serve(
        routes: Vec<(&'static str, u16, Vec<u8>)>,
        requests: usize,
    ) -> (String, JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let handle = thread::spawn(move || {
            for _ in 0..requests {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let path = read_request_path(&stream);
                let (status, body) = routes
                    .iter()
                    .find(|(route, _, _)| *route == path)
                    .map(|(_, status, body)| (*status, body.clone()))
                    .unwrap_or((404, Vec::new()));
                let reason = match status {
                    200 => "OK",
                    404 => "Not Found",
                    _ => "Error",
                };
                let head = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        (base, handle)
    }

    fn read_request_path(stream: &TcpStream) -> String {
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut request_line = String::new();
        let _ = reader.read_line(&mut request_line);
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                break;
            }
        }
        request_line
            .split_whitespace()
            .nth(1)
            .unwrap_or("")
            .to_owned()
    }

    fn release_for(base: &str, setup_bytes: u64) -> Release {
        Release {
            version: Version::parse("0.2.0").unwrap(),
            notes: String::new(),
            setup: Asset {
                name: "bedub-0.2.0-windows-x64-setup.exe".into(),
                url: format!("{base}/bedub-0.2.0-windows-x64-setup.exe"),
                bytes: setup_bytes,
            },
            checksums_url: format!("{base}/SHA256SUMS.txt"),
        }
    }

    #[test]
    fn downloads_and_verifies_the_installer() {
        // SHA-256 of "installer bytes", from an independent worked example.
        let bytes = b"installer bytes".to_vec();
        let sums =
            "e34210a6de4f653edf588301431c3d69a633638cbf587345cc50a7fed9f38f4c  bedub-0.2.0-windows-x64-setup.exe\n";
        let (base, handle) = serve(
            vec![
                ("/SHA256SUMS.txt", 200, sums.as_bytes().to_vec()),
                ("/bedub-0.2.0-windows-x64-setup.exe", 200, bytes.clone()),
            ],
            2,
        );
        let release = release_for(&base, bytes.len() as u64);
        let dir = temp_dir("verified");
        let progress = AtomicU64::new(0);
        let path = download(&release, &dir, &progress).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(progress.load(Ordering::Relaxed), bytes.len() as u64);
        handle.join().unwrap();
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_checksum_mismatch_discards_the_installer() {
        let bytes = b"tampered installer".to_vec();
        let sums = format!("{}  bedub-0.2.0-windows-x64-setup.exe\n", "0".repeat(64));
        let (base, handle) = serve(
            vec![
                ("/SHA256SUMS.txt", 200, sums.into_bytes()),
                ("/bedub-0.2.0-windows-x64-setup.exe", 200, bytes.clone()),
            ],
            2,
        );
        let release = release_for(&base, bytes.len() as u64);
        let dir = temp_dir("mismatch");
        let progress = AtomicU64::new(0);
        let error = download(&release, &dir, &progress).unwrap_err();
        assert!(error.contains("checksum"), "{error}");
        assert!(!dir.join(&release.setup.name).exists());
        assert!(!dir.join(format!("{}.part", release.setup.name)).exists());
        handle.join().unwrap();
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_size_mismatch_discards_the_partial_installer() {
        let bytes = b"installer bytes".to_vec();
        let sums = "e34210a6de4f653edf588301431c3d69a633638cbf587345cc50a7fed9f38f4c  bedub-0.2.0-windows-x64-setup.exe\n";
        for declared in [0, bytes.len() as u64 - 1, bytes.len() as u64 + 1] {
            let (base, handle) = serve(
                vec![
                    ("/SHA256SUMS.txt", 200, sums.as_bytes().to_vec()),
                    ("/bedub-0.2.0-windows-x64-setup.exe", 200, bytes.clone()),
                ],
                2,
            );
            let release = release_for(&base, declared);
            let dir = temp_dir(&format!("size-{declared}"));
            let progress = AtomicU64::new(0);
            let error = download(&release, &dir, &progress).unwrap_err();
            assert!(error.contains("update download"), "{declared}: {error}");
            assert!(!dir.join(&release.setup.name).exists());
            assert!(!dir.join(format!("{}.part", release.setup.name)).exists());
            handle.join().unwrap();
            let _ = fs::remove_dir_all(dir);
        }
    }

    #[test]
    #[cfg(debug_assertions)]
    fn fake_update_accepts_only_known_values() {
        for value in ["ready", "fail", "success"] {
            assert!(dev::Mode::parse(Some(value)).is_some(), "{value}");
        }
        for value in [None, Some(""), Some("other")] {
            assert!(dev::Mode::parse(value).is_none(), "{value:?}");
        }
    }

    #[test]
    fn http_failures_leave_no_installer_or_partial_file() {
        // The checksum request answers 404.
        let bytes = b"installer bytes".to_vec();
        let (base, handle) = serve(
            vec![("/bedub-0.2.0-windows-x64-setup.exe", 200, bytes.clone())],
            1,
        );
        let release = release_for(&base, bytes.len() as u64);
        let dir = temp_dir("http-checksum");
        let progress = AtomicU64::new(0);
        let error = download(&release, &dir, &progress).unwrap_err();
        assert!(error.contains("404"), "{error}");
        assert!(!dir.join(&release.setup.name).exists());
        assert!(!dir.join(format!("{}.part", release.setup.name)).exists());
        handle.join().unwrap();
        let _ = fs::remove_dir_all(dir);

        // The checksum answers 200, then the setup request answers 500.
        let sums = "e34210a6de4f653edf588301431c3d69a633638cbf587345cc50a7fed9f38f4c  bedub-0.2.0-windows-x64-setup.exe\n";
        let (base, handle) = serve(
            vec![
                ("/SHA256SUMS.txt", 200, sums.as_bytes().to_vec()),
                ("/bedub-0.2.0-windows-x64-setup.exe", 500, Vec::new()),
            ],
            2,
        );
        let release = release_for(&base, bytes.len() as u64);
        let dir = temp_dir("http-setup");
        let progress = AtomicU64::new(0);
        let error = download(&release, &dir, &progress).unwrap_err();
        assert!(error.contains("500"), "{error}");
        assert!(!dir.join(&release.setup.name).exists());
        assert!(!dir.join(format!("{}.part", release.setup.name)).exists());
        handle.join().unwrap();
        let _ = fs::remove_dir_all(dir);
    }
}
