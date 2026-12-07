//! Updates of Doppel for Claude itself. Claude and the instances are not involved: on macOS instances rebuild
//! themselves from the installed Claude, and on Windows they are shortcuts to it.
//!
//! **Where updates come from.** The GitHub releases of the project, the same files `install.sh` and `install.ps1`
//! install. A check downloads one small file, the `SHA256SUMS.txt` of the latest release, from
//! `releases/latest/download/` (a plain download: no API call, so no rate limit). Every release lists all of its
//! files there, named `Doppel-for-Claude_<version>_<platform>`, so that one file tells both the latest version
//! and the checksum of the file this system installs from. GitHub's "latest" never points at a prerelease.
//!
//! **What an update does,** only from the button the user pressed ([`install`]):
//!
//! 1. downloads the file of this system from the release of that exact version, with `curl` (the one of the
//!    system: no quarantine attribute on macOS, no mark of the web on Windows), into a temporary folder;
//! 2. checks its SHA-256 against `SHA256SUMS.txt`. Any mismatch stops, with nothing changed;
//! 3. installs it:
//!    * **macOS** (`.app.zip`): unpacks it with `ditto` next to the running app, checks the bundle identifier,
//!      the version and the code signature, and swaps the two bundles with two renames (the old one is put back
//!      if the second rename fails). A running app keeps working when its bundle is renamed. A small shell waits
//!      for this process to end and opens the new app;
//!    * **Windows** (`-setup.exe`): starts the NSIS installer with `/S /UPDATE /R /D=<this folder>`: silent,
//!      update mode (no new shortcuts), restart the app when done. It closes the app if it is still open.
//!      An open instance keeps `doppel-launcher.exe` running (it stays until its Claude ends), and Windows does
//!      not let an installer overwrite a running program, but it does let it be renamed: each sidecar is first
//!      renamed to `<name>.old` and copied back, so the installer replaces an unused copy and the open instances
//!      keep running from the renamed one, which is removed on a later start ([`clean_leftovers`]).
//!
//! The release is not signed with a key of its own (the macOS app is ad-hoc signed and not notarized, the Windows
//! installer is not signed): the checksum guards against a corrupt or truncated download, and HTTPS from GitHub
//! guards the rest, exactly like the install scripts.
//!
//! **Never in tests:** [`self_update_allowed`] is false under `cfg(test)` and with `DOPPEL_TEST_NO_UI`, and the
//! frontend uses the mock backend outside Tauri. Tests drive the logic with a fake [`Fetch`] and temporary folders.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use fs4::FileExt;
use semver::Version;
use serde::Serialize;
use sha2::{Digest, Sha256};

/// The GitHub repository the releases come from.
pub const REPO: &str = "caianmeirelescm/claude-doppel";
/// The checksum file of every release.
pub const SUMS_FILE: &str = "SHA256SUMS.txt";
/// Bundle identifier of the app (`tauri.conf.json`); a macOS update never replaces anything else.
pub const BUNDLE_ID: &str = "io.github.caianmeirelescm.doppel";
/// Name of the app bundle inside the macOS zip.
pub const APP_BUNDLE: &str = "Doppel for Claude.app";
/// Every release file starts with this.
const ASSET_PREFIX: &str = "Doppel-for-Claude_";
/// The endings of the release files, after the version.
const ASSET_SUFFIXES: [&str; 4] = [
    "_aarch64.app.zip",
    "_aarch64.dmg",
    "_x64-setup.exe",
    "_arm64-setup.exe",
];
/// Prefix of the temporary folders of downloads.
const TEMP_PREFIX: &str = "doppel-update-";
/// A file in each download folder that the update using it keeps locked, so another Doppel leaves the folder alone.
const IN_USE_FILE: &str = ".in-use";
/// A download folder without [`IN_USE_FILE`] (it is made just after the folder) is removed only after this long.
const UNLOCKED_GRACE: Duration = Duration::from_secs(24 * 60 * 60);
/// Most bytes `SHA256SUMS.txt` may have.
const SUMS_MAX_BYTES: usize = 64 * 1024;

// ---------------------------------------------------------------------------------------------
// Releases
// ---------------------------------------------------------------------------------------------

/// Where the checksums of the latest release are.
#[must_use]
pub fn latest_sums_url() -> String {
    format!("https://github.com/{REPO}/releases/latest/download/{SUMS_FILE}")
}

/// Where a file of the release of `version` is.
#[must_use]
pub fn download_url(version: &Version, file: &str) -> String {
    format!("https://github.com/{REPO}/releases/download/v{version}/{file}")
}

/// The page of the release of `version`.
#[must_use]
pub fn release_page(version: &Version) -> String {
    format!("https://github.com/{REPO}/releases/tag/v{version}")
}

/// The ending of the release file that updates a system (`std::env::consts::OS` and `ARCH`), if there is one.
#[must_use]
pub fn asset_suffix(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("macos", "aarch64") => Some("_aarch64.app.zip"),
        ("windows", "x86_64") => Some("_x64-setup.exe"),
        ("windows", "aarch64") => Some("_arm64-setup.exe"),
        _ => None,
    }
}

/// One line of `SHA256SUMS.txt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SumEntry {
    /// The checksum, in lowercase hex.
    pub sha256: String,
    /// The file name.
    pub file: String,
}

/// What a release offers: its version and the checksums of its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// The version of every release file.
    pub version: Version,
    /// The lines of `SHA256SUMS.txt`.
    pub sums: Vec<SumEntry>,
}

impl Release {
    /// Reads `SHA256SUMS.txt`. Fails closed: a malformed line, a file listed twice, no release file or release files
    /// of different versions are all errors.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut sums: Vec<SumEntry> = Vec::new();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let mut parts = line.splitn(2, char::is_whitespace);
            let (Some(hash), Some(file)) = (parts.next(), parts.next()) else {
                return Err(format!("{SUMS_FILE} has a malformed line: {line:?}"));
            };
            let file = file.trim_start().trim_start_matches('*').to_owned();
            if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) || file.is_empty() {
                return Err(format!("{SUMS_FILE} has a malformed line: {line:?}"));
            }
            if sums.iter().any(|s| s.file == file) {
                return Err(format!("{SUMS_FILE} lists {file} more than once"));
            }
            sums.push(SumEntry {
                sha256: hash.to_ascii_lowercase(),
                file,
            });
        }
        let mut version: Option<Version> = None;
        for entry in &sums {
            let Some(found) = version_of(&entry.file) else {
                continue;
            };
            match &version {
                Some(v) if *v != found => {
                    return Err(format!(
                        "{SUMS_FILE} lists files of two versions ({v} and {found})"
                    ));
                }
                Some(_) => {}
                None => version = Some(found),
            }
        }
        let version =
            version.ok_or_else(|| format!("{SUMS_FILE} lists no Doppel for Claude file"))?;
        Ok(Self { version, sums })
    }

    /// The release file with `suffix`, and its checksum.
    #[must_use]
    pub fn asset(&self, suffix: &str) -> Option<&SumEntry> {
        let name = format!("{ASSET_PREFIX}{}{suffix}", self.version);
        self.sums.iter().find(|s| s.file == name)
    }
}

/// The version in the name of a release file (`Doppel-for-Claude_<version>_<platform>`).
fn version_of(file: &str) -> Option<Version> {
    let rest = file.strip_prefix(ASSET_PREFIX)?;
    let version = ASSET_SUFFIXES.iter().find_map(|s| rest.strip_suffix(s))?;
    Version::parse(version).ok()
}

// ---------------------------------------------------------------------------------------------
// Where this app is installed
// ---------------------------------------------------------------------------------------------

/// How this copy of the app can be updated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    /// A `Doppel for Claude.app` in a folder this user can write to (macOS).
    MacBundle(PathBuf),
    /// The folder of an NSIS installation (Windows): it has `uninstall.exe`.
    WindowsDir(PathBuf),
    /// Updates have to be installed by hand; the text says why.
    Manual(String),
}

/// Where the running app is installed, and whether it can replace itself there.
#[must_use]
pub fn current_location() -> Location {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => return Location::Manual(format!("Cannot find the running app: {e}.")),
    };
    location_of(&exe)
}

#[cfg(target_os = "macos")]
fn location_of(exe: &Path) -> Location {
    let exe = exe.canonicalize().unwrap_or_else(|_| exe.to_path_buf());
    let Some(bundle) = exe.ancestors().nth(3).filter(|b| {
        b.extension().is_some_and(|e| e == "app")
            && exe
                .parent()
                .and_then(Path::file_name)
                .is_some_and(|n| n == "MacOS")
    }) else {
        return Location::Manual(
            "This copy of Doppel is a development build, not an installed app.".to_owned(),
        );
    };
    if bundle.to_string_lossy().contains("/AppTranslocation/") {
        return Location::Manual(
            "macOS runs this copy from a temporary read-only place. Move Doppel for Claude to the Applications \
             folder, open it from there and try again."
                .to_owned(),
        );
    }
    if macos::bundle_info(bundle).map(|(id, _)| id).as_deref() != Some(BUNDLE_ID) {
        return Location::Manual(format!("{} is not Doppel for Claude.", bundle.display()));
    }
    let parent = bundle.parent().unwrap_or(Path::new("/"));
    if !writable(parent) {
        return Location::Manual(format!(
            "Doppel cannot write to {}. Update it with the installer instead.",
            parent.display()
        ));
    }
    Location::MacBundle(bundle.to_path_buf())
}

#[cfg(windows)]
fn location_of(exe: &Path) -> Location {
    let Some(dir) = exe.parent() else {
        return Location::Manual("Cannot find the folder of the running app.".to_owned());
    };
    if !dir.join("uninstall.exe").is_file() {
        return Location::Manual(
            "This copy of Doppel is a development build, not an installed app.".to_owned(),
        );
    }
    if !writable(dir) {
        return Location::Manual(format!(
            "Doppel cannot write to {}. Update it with the installer instead.",
            dir.display()
        ));
    }
    Location::WindowsDir(dir.to_path_buf())
}

#[cfg(not(any(target_os = "macos", windows)))]
fn location_of(_exe: &Path) -> Location {
    Location::Manual("Doppel for Claude cannot update itself on this system.".to_owned())
}

/// Whether a file can be created in `dir` (it is removed at once).
#[cfg(any(target_os = "macos", windows))]
fn writable(dir: &Path) -> bool {
    tempfile::Builder::new()
        .prefix(".doppel-write-test")
        .tempfile_in(dir)
        .is_ok()
}

// ---------------------------------------------------------------------------------------------
// Checking
// ---------------------------------------------------------------------------------------------

/// How an available update can be installed here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallSupport {
    /// The app downloads, checks and installs it, then opens again.
    Automatic,
    /// The release has no file for this system (an Intel Mac, for example): build from source.
    NoBuild,
    /// The app cannot replace itself where it is (`reason` says why): use the installer or the release page.
    Manual,
}

/// The answer of `check_for_update`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateCheck {
    /// The version that runs.
    pub current_version: String,
    /// The version of the latest release.
    pub latest_version: String,
    /// Whether the latest release is newer than the running app.
    pub available: bool,
    /// The page of the latest release (notes and files).
    pub release_url: String,
    /// How the update can be installed here.
    pub install: InstallSupport,
    /// Why it cannot be installed automatically (for `no_build` and `manual`).
    pub reason: Option<String>,
}

/// What a check found that `install` needs: the file to download, its checksum and where it goes. Kept by the
/// backend, so the frontend never passes a URL or a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingUpdate {
    /// The version to install.
    pub version: Version,
    /// The release file.
    pub file: String,
    /// Its checksum, in lowercase hex.
    pub sha256: String,
    /// Where the running app is.
    pub location: Location,
}

/// Downloads with HTTPS.
pub trait Fetch: Send + Sync {
    /// A small text file.
    fn text(&self, url: &str) -> Result<String, String>;
    /// A file, saved at `dest`.
    fn file(&self, url: &str, dest: &Path) -> Result<(), String>;
}

/// Compares the latest release with the running version `current`. Returns what to show, and what `install`
/// needs when an update can be installed automatically.
pub fn check(
    fetch: &dyn Fetch,
    current: &Version,
    suffix: Option<&str>,
    location: Location,
) -> Result<(UpdateCheck, Option<PendingUpdate>), String> {
    let text = fetch
        .text(&latest_sums_url())
        .map_err(|e| format!("Cannot look up the latest release: {e}"))?;
    let release = Release::parse(&text)?;
    let available = release.version > *current;
    let asset = suffix.and_then(|s| release.asset(s));
    let (install, reason) = match (&asset, &location) {
        (None, _) => (
            InstallSupport::NoBuild,
            Some("The release has no prebuilt app for this computer. Build it from source (see the README).".to_owned()),
        ),
        (Some(_), Location::Manual(why)) => (InstallSupport::Manual, Some(why.clone())),
        (Some(_), _) => (InstallSupport::Automatic, None),
    };
    let pending = match asset {
        Some(entry) if available && install == InstallSupport::Automatic => Some(PendingUpdate {
            version: release.version.clone(),
            file: entry.file.clone(),
            sha256: entry.sha256.clone(),
            location,
        }),
        _ => None,
    };
    let check = UpdateCheck {
        current_version: current.to_string(),
        latest_version: release.version.to_string(),
        available,
        release_url: release_page(&release.version),
        install,
        reason,
    };
    Ok((check, pending))
}

// ---------------------------------------------------------------------------------------------
// Installing
// ---------------------------------------------------------------------------------------------

/// Where an update is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdatePhase {
    /// Downloading the release file.
    Downloading,
    /// Checking its SHA-256.
    Verifying,
    /// Replacing the app.
    Installing,
    /// Done: the app closes and opens again.
    Restarting,
}

/// Whether this process may replace itself. Never under `cfg(test)` or with `DOPPEL_TEST_NO_UI` set: no test may
/// update, close or reopen the app.
#[must_use]
pub fn self_update_allowed() -> bool {
    !cfg!(test) && std::env::var_os("DOPPEL_TEST_NO_UI").is_none_or(|v| v.is_empty() || v == "0")
}

/// Downloads, checks and installs `pending`, then arranges for the new app to open once this process ends. The
/// caller quits the app afterwards. Nothing is changed when the download or the checksum fails.
pub fn install(
    fetch: &dyn Fetch,
    pending: &PendingUpdate,
    phase: &dyn Fn(UpdatePhase),
) -> Result<(), String> {
    if !self_update_allowed() {
        return Err("Doppel does not update itself in tests.".to_owned());
    }
    let dir = DownloadDir::new_in(&std::env::temp_dir())?;
    let file = download(fetch, pending, dir.path(), phase)?;
    phase(UpdatePhase::Installing);
    match &pending.location {
        #[cfg(target_os = "macos")]
        Location::MacBundle(bundle) => {
            macos::install(&file, bundle, &pending.version)?;
            macos::reopen_when_closed(bundle)
        }
        #[cfg(windows)]
        Location::WindowsDir(dir_of_app) => {
            free_sidecars(dir_of_app)
                .map_err(|e| format!("Cannot prepare {}: {e}", dir_of_app.display()))?;
            // The installer runs after this process ends, so its folder must stay.
            let _kept = dir.keep();
            windows::start_installer(&file, dir_of_app)
        }
        Location::Manual(why) => Err(why.clone()),
        // Other systems never get here: a check offers them no automatic update (see `asset_suffix`).
        #[allow(unreachable_patterns)]
        _ => {
            let _ = file;
            Err("Doppel for Claude cannot update itself on this system.".to_owned())
        }
    }
}

/// The temporary folder of one download, locked while this process uses it: [`clean_leftovers`] in another Doppel
/// skips it. Removed when dropped.
pub struct DownloadDir {
    // Held, never read. Declared first, so it closes before the folder is removed (Windows cannot remove an open
    // file).
    _lock: File,
    dir: tempfile::TempDir,
}

impl DownloadDir {
    /// A new download folder in `base` (the system temporary folder outside tests).
    pub fn new_in(base: &Path) -> Result<Self, String> {
        let dir = tempfile::Builder::new()
            .prefix(TEMP_PREFIX)
            .tempdir_in(base)
            .map_err(|e| format!("Cannot create a temporary folder: {e}"))?;
        let path = dir.path().join(IN_USE_FILE);
        let lock =
            File::create(&path).map_err(|e| format!("Cannot create {}: {e}", path.display()))?;
        FileExt::try_lock(&lock).map_err(|e| format!("Cannot lock {}: {e}", path.display()))?;
        Ok(Self { _lock: lock, dir })
    }

    /// The folder.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Keeps the folder after this process ends (the Windows installer runs from it). The lock ends with the
    /// process.
    #[cfg(windows)]
    fn keep(self) -> PathBuf {
        let Self { _lock: lock, dir } = self;
        std::mem::forget(lock);
        dir.keep()
    }
}

/// Downloads the release file of `pending` into `dir` and checks it. Returns its path.
pub fn download(
    fetch: &dyn Fetch,
    pending: &PendingUpdate,
    dir: &Path,
    phase: &dyn Fn(UpdatePhase),
) -> Result<PathBuf, String> {
    phase(UpdatePhase::Downloading);
    let path = dir.join(&pending.file);
    fetch
        .file(&download_url(&pending.version, &pending.file), &path)
        .map_err(|e| format!("Cannot download {}: {e}", pending.file))?;
    phase(UpdatePhase::Verifying);
    let actual = sha256_of(&path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    if actual != pending.sha256 {
        let _ = fs::remove_file(&path);
        return Err(format!(
            "The checksum of {} does not match {SUMS_FILE}. The download is corrupt or was modified. Nothing was \
             changed.",
            pending.file
        ));
    }
    Ok(path)
}

/// The SHA-256 of a file, in lowercase hex.
pub fn sha256_of(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0_u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Why [`swap`] failed.
#[cfg(any(target_os = "macos", test))]
#[derive(Debug)]
pub enum SwapError {
    /// Nothing changed: the current app is where it was.
    Unchanged(io::Error),
    /// The new app could not be put in place (`error`) and the current one could not be put back (`restore`): it is
    /// still at `aside`, which the caller must keep.
    Stranded {
        /// Why the new app could not be put in place.
        error: io::Error,
        /// Why the current app could not be put back.
        restore: io::Error,
    },
}

/// Puts `new_app` where `current` is: `current` goes to `aside` first and comes back if the second rename fails.
/// Both must be on one volume (the caller unpacks next to `current`).
#[cfg(any(target_os = "macos", test))]
pub fn swap(current: &Path, new_app: &Path, aside: &Path) -> Result<(), SwapError> {
    swap_with(current, new_app, aside, &|from, to| fs::rename(from, to))
}

/// [`swap`] with the renames done by `rename` (tests make it fail).
#[cfg(any(target_os = "macos", test))]
fn swap_with(
    current: &Path,
    new_app: &Path,
    aside: &Path,
    rename: &dyn Fn(&Path, &Path) -> io::Result<()>,
) -> Result<(), SwapError> {
    rename(current, aside).map_err(SwapError::Unchanged)?;
    if let Err(error) = rename(new_app, current) {
        return Err(match rename(aside, current) {
            Ok(()) => SwapError::Unchanged(error),
            Err(restore) => SwapError::Stranded { error, restore },
        });
    }
    Ok(())
}

/// The sidecars an NSIS update replaces next to the app.
#[cfg(any(windows, test))]
const SIDECARS: [&str; 2] = ["doppel-launcher.exe", "doppel.exe"];

/// Renames each sidecar of `dir` to `<name>.old` and copies it back, so the installer can replace it even while an
/// open instance runs the renamed file. A sidecar that is missing is skipped.
#[cfg(any(windows, test))]
pub fn free_sidecars(dir: &Path) -> io::Result<()> {
    for name in SIDECARS {
        let path = dir.join(name);
        if !path.is_file() {
            continue;
        }
        let aside = free_aside_name(dir, name);
        fs::rename(&path, &aside)?;
        if let Err(e) = fs::copy(&aside, &path) {
            let _ = fs::remove_file(&path);
            let _ = fs::rename(&aside, &path);
            return Err(e);
        }
    }
    Ok(())
}

/// `<name>.old`, or `<name>.old<n>` when an older one is still in use.
#[cfg(any(windows, test))]
fn free_aside_name(dir: &Path, name: &str) -> PathBuf {
    let mut n = 0_u32;
    loop {
        let candidate = dir.join(if n == 0 {
            format!("{name}.old")
        } else {
            format!("{name}.old{n}")
        });
        if !candidate.exists() || fs::remove_file(&candidate).is_ok() {
            return candidate;
        }
        n += 1;
    }
}

/// Whether `file` is a sidecar renamed by [`free_sidecars`].
#[cfg(any(windows, test))]
fn is_sidecar_leftover(file: &str) -> bool {
    SIDECARS.iter().any(|name| {
        file.strip_prefix(name)
            .and_then(|rest| rest.strip_prefix(".old"))
            .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// Removes what earlier updates left: the temporary downloads that no update uses any more and, on Windows, the
/// renamed sidecars that no open instance uses any more. Best effort; called when the app starts.
pub fn clean_leftovers() {
    remove_unused_downloads(&std::env::temp_dir(), SystemTime::now());
    #[cfg(windows)]
    if let Location::WindowsDir(dir) = current_location() {
        remove_sidecar_leftovers(&dir);
    }
}

/// Removes the download folders in `base` that no update holds (see [`DownloadDir`]). A folder whose lock file is
/// missing may have just been made, so it stays until it is older than [`UNLOCKED_GRACE`] at `now`.
pub fn remove_unused_downloads(base: &Path, now: SystemTime) {
    let Ok(entries) = fs::read_dir(base) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with(TEMP_PREFIX) {
            continue;
        }
        let dir = entry.path();
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let unused = match OpenOptions::new().write(true).open(dir.join(IN_USE_FILE)) {
            // Taking the lock proves its update ended; the file is closed again before the folder goes.
            Ok(file) => FileExt::try_lock(&file).is_ok(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|modified| is_stale(modified, now)),
            Err(_) => false,
        };
        if unused {
            let _ = fs::remove_dir_all(&dir);
        }
    }
}

/// Whether something last changed at `modified` is older than [`UNLOCKED_GRACE`] at `now`.
fn is_stale(modified: SystemTime, now: SystemTime) -> bool {
    now.duration_since(modified)
        .is_ok_and(|age| age > UNLOCKED_GRACE)
}

/// Removes the renamed sidecars of `dir` that are not running any more.
#[cfg(any(windows, test))]
pub fn remove_sidecar_leftovers(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if is_sidecar_leftover(&entry.file_name().to_string_lossy()) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Downloads with the system's curl
// ---------------------------------------------------------------------------------------------

/// [`Fetch`] with the `curl` of the system (`/usr/bin/curl` on macOS, `System32\curl.exe` on Windows 11): HTTPS
/// only, also after redirects, TLS 1.2 or newer.
#[derive(Debug, Default)]
pub struct Curl;

impl Curl {
    fn program() -> PathBuf {
        #[cfg(windows)]
        {
            let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
            PathBuf::from(root).join("System32").join("curl.exe")
        }
        #[cfg(target_os = "macos")]
        {
            PathBuf::from("/usr/bin/curl")
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            PathBuf::from("curl")
        }
    }

    fn command(url: &str) -> Command {
        let mut command = Command::new(Self::program());
        command
            .args([
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--tlsv1.2",
                "--retry",
                "2",
                "--connect-timeout",
                "20",
                "--max-time",
                "900",
                "--user-agent",
            ])
            .arg(concat!("doppel-for-claude/", env!("CARGO_PKG_VERSION")))
            .arg(url)
            .stdin(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        command
    }

    fn run(mut command: Command) -> Result<Vec<u8>, String> {
        let output = command
            .output()
            .map_err(|e| format!("cannot run curl: {e}"))?;
        if output.status.success() {
            return Ok(output.stdout);
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        Err(match output.status.code() {
            Some(6 | 7 | 28) => {
                format!("GitHub cannot be reached. Check your connection. ({detail})")
            }
            Some(22) => format!("GitHub has no such file. ({detail})"),
            _ => format!("the download failed. ({detail})"),
        })
    }
}

impl Fetch for Curl {
    fn text(&self, url: &str) -> Result<String, String> {
        let mut command = Self::command(url);
        command.args(["--max-filesize", &SUMS_MAX_BYTES.to_string()]);
        let bytes = Self::run(command)?;
        String::from_utf8(bytes).map_err(|_| format!("{SUMS_FILE} is not text"))
    }

    fn file(&self, url: &str, dest: &Path) -> Result<(), String> {
        let mut command = Self::command(url);
        command.arg("--output").arg(dest);
        Self::run(command).map(|_| ())
    }
}

// ---------------------------------------------------------------------------------------------
// macOS
// ---------------------------------------------------------------------------------------------

#[cfg(target_os = "macos")]
mod macos {
    use std::fs;
    use std::os::unix::process::CommandExt;
    use std::path::Path;
    use std::process::{Command, Stdio};

    use semver::Version;

    use super::{APP_BUNDLE, BUNDLE_ID, SwapError, swap};

    /// Where the installed app waits in the staging folder while the new one takes its place.
    const PREVIOUS_APP: &str = "previous.app";

    /// The `CFBundleIdentifier` and `CFBundleShortVersionString` of an app.
    pub fn bundle_info(app: &Path) -> Option<(String, String)> {
        let value = plist::Value::from_file(app.join("Contents/Info.plist")).ok()?;
        let dict = value.as_dictionary()?;
        let get = |key: &str| {
            dict.get(key)
                .and_then(plist::Value::as_string)
                .map(str::to_owned)
        };
        Some((
            get("CFBundleIdentifier")?,
            get("CFBundleShortVersionString").unwrap_or_default(),
        ))
    }

    fn run(program: &str, args: &[&std::ffi::OsStr]) -> Result<(), String> {
        let output = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("cannot run {program}: {e}"))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "{program} failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ))
        }
    }

    /// Unpacks `zip` next to `bundle`, checks the new app and swaps it in.
    pub fn install(zip: &Path, bundle: &Path, version: &Version) -> Result<(), String> {
        let parent = bundle
            .parent()
            .ok_or_else(|| format!("{} has no parent folder", bundle.display()))?;
        // Next to the app, so the swap is a rename on one volume. Removed (with the old app) when dropped.
        let stage = tempfile::Builder::new()
            .prefix(".doppel-update.")
            .tempdir_in(parent)
            .map_err(|e| format!("Cannot create a folder in {}: {e}", parent.display()))?;
        run(
            "/usr/bin/ditto",
            &[
                "-x".as_ref(),
                "-k".as_ref(),
                zip.as_os_str(),
                stage.path().as_os_str(),
            ],
        )?;
        let new_app = stage.path().join(APP_BUNDLE);
        let entries = fs::read_dir(stage.path()).map(Iterator::count).unwrap_or(0);
        let real_dir = fs::symlink_metadata(&new_app).is_ok_and(|m| m.is_dir());
        if entries != 1 || !real_dir {
            return Err(format!(
                "The download does not contain just {APP_BUNDLE}. Nothing was changed."
            ));
        }
        match bundle_info(&new_app) {
            Some((id, v)) if id == BUNDLE_ID && v == version.to_string() => {}
            Some((id, v)) => {
                return Err(format!(
                    "The downloaded app is {id} {v}, not {BUNDLE_ID} {version}. Nothing was changed."
                ));
            }
            None => {
                return Err(
                    "The downloaded app has no readable Info.plist. Nothing was changed."
                        .to_owned(),
                );
            }
        }
        run(
            "/usr/bin/codesign",
            &[
                "--verify".as_ref(),
                "--deep".as_ref(),
                "--strict".as_ref(),
                new_app.as_os_str(),
            ],
        )
        .map_err(|e| {
            format!("The signature of the downloaded app is not valid ({e}). Nothing was changed.")
        })?;
        // curl and ditto do not quarantine; remove the mark if something else added it.
        let _ = run(
            "/usr/bin/xattr",
            &[
                "-dr".as_ref(),
                "com.apple.quarantine".as_ref(),
                new_app.as_os_str(),
            ],
        );
        match swap(bundle, &new_app, &stage.path().join(PREVIOUS_APP)) {
            Ok(()) => Ok(()),
            Err(SwapError::Unchanged(e)) => Err(format!(
                "Cannot replace {}: {e}. The app was left as it was.",
                bundle.display()
            )),
            Err(SwapError::Stranded { error, restore }) => {
                // The staging folder holds the only copy of the installed app now: it must not be removed.
                let kept = stage.keep();
                Err(format!(
                    "Cannot replace {} ({error}) nor put it back ({restore}). The previous app was kept at {}. Move \
                     it back to {} to use it again.",
                    bundle.display(),
                    kept.join(PREVIOUS_APP).display(),
                    bundle.display()
                ))
            }
        }
    }

    /// Opens `bundle` once this process has ended.
    pub fn reopen_when_closed(bundle: &Path) -> Result<(), String> {
        Command::new("/bin/sh")
            .arg("-c")
            .arg(r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; exec /usr/bin/open "$2""#)
            .arg("doppel-reopen")
            .arg(std::process::id().to_string())
            .arg(bundle)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("The update is installed, but Doppel cannot open it again ({e}). Open it yourself."))
    }
}

// ---------------------------------------------------------------------------------------------
// Windows
// ---------------------------------------------------------------------------------------------

#[cfg(windows)]
mod windows {
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::{Command, Stdio};

    /// Starts the NSIS installer detached: silent, update mode, into `dir`, and restart the app when done.
    pub fn start_installer(setup: &Path, dir: &Path) -> Result<(), String> {
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        let dir = dir.to_string_lossy();
        let dir = dir.strip_prefix(r"\\?\").unwrap_or(&dir);
        Command::new(setup)
            // NSIS reads `/D=` raw: it must come last and must not be quoted.
            .raw_arg(format!("/S /UPDATE /R /D={dir}"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Cannot start the installer: {e}"))
    }
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::testing::FakeFetch;

    const HASH_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const HASH_B: &str = "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";

    fn sums(version: &str) -> String {
        format!(
            "{HASH_A}  Doppel-for-Claude_{version}_aarch64.app.zip\n\
             {HASH_A}  Doppel-for-Claude_{version}_aarch64.dmg\n\
             {HASH_B} *Doppel-for-Claude_{version}_x64-setup.exe\n\
             {HASH_A}  Doppel-for-Claude_{version}_arm64-setup.exe\n"
        )
    }

    fn fetch_with(sums_text: &str) -> FakeFetch {
        FakeFetch::with_latest(sums_text)
    }

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn urls_point_at_the_release_of_the_exact_version() {
        assert_eq!(
            latest_sums_url(),
            "https://github.com/caianmeirelescm/claude-doppel/releases/latest/download/SHA256SUMS.txt"
        );
        assert_eq!(
            download_url(&v("0.3.0"), "a.zip"),
            "https://github.com/caianmeirelescm/claude-doppel/releases/download/v0.3.0/a.zip"
        );
        assert_eq!(
            release_page(&v("0.3.0")),
            "https://github.com/caianmeirelescm/claude-doppel/releases/tag/v0.3.0"
        );
    }

    #[test]
    fn every_release_platform_has_its_file() {
        assert_eq!(asset_suffix("macos", "aarch64"), Some("_aarch64.app.zip"));
        assert_eq!(asset_suffix("windows", "x86_64"), Some("_x64-setup.exe"));
        assert_eq!(asset_suffix("windows", "aarch64"), Some("_arm64-setup.exe"));
        assert_eq!(asset_suffix("macos", "x86_64"), None);
        assert_eq!(asset_suffix("linux", "x86_64"), None);
    }

    #[test]
    fn the_checksum_file_gives_the_version_and_every_checksum() {
        let release = Release::parse(&sums("0.3.0")).unwrap();
        assert_eq!(release.version, v("0.3.0"));
        assert_eq!(release.sums.len(), 4);
        let setup = release.asset("_x64-setup.exe").unwrap();
        assert_eq!(setup.file, "Doppel-for-Claude_0.3.0_x64-setup.exe");
        assert_eq!(setup.sha256, HASH_B.to_ascii_lowercase());
        assert!(release.asset("_riscv.zip").is_none());

        let pre = Release::parse(&sums("0.4.0-rc.1")).unwrap();
        assert_eq!(pre.version, v("0.4.0-rc.1"));
    }

    #[test]
    fn a_doubtful_checksum_file_is_refused() {
        let line = |hash: &str, file: &str| format!("{hash}  {file}\n");
        for bad in [
            String::new(),
            line(HASH_A, "notes.txt"),
            line("abc", "Doppel-for-Claude_0.3.0_x64-setup.exe"),
            format!("{HASH_A}\n"),
            format!(
                "{}{}",
                line(HASH_A, "Doppel-for-Claude_0.3.0_x64-setup.exe"),
                line(HASH_A, "Doppel-for-Claude_0.3.0_x64-setup.exe")
            ),
            format!(
                "{}{}",
                line(HASH_A, "Doppel-for-Claude_0.3.0_x64-setup.exe"),
                line(HASH_A, "Doppel-for-Claude_0.2.9_aarch64.dmg")
            ),
        ] {
            assert!(Release::parse(&bad).is_err(), "{bad:?}");
        }
        // Other files are allowed, as long as the release files agree.
        let mixed = format!("{}{HASH_A}  notes.txt\n", sums("0.3.0"));
        assert_eq!(Release::parse(&mixed).unwrap().version, v("0.3.0"));
    }

    #[test]
    fn a_newer_release_is_offered_with_what_install_needs() {
        let fetch = fetch_with(&sums("0.3.0"));
        let location = Location::WindowsDir(PathBuf::from("app"));
        let (found, pending) = check(
            &fetch,
            &v("0.2.1"),
            Some("_x64-setup.exe"),
            location.clone(),
        )
        .unwrap();
        assert!(found.available);
        assert_eq!(found.current_version, "0.2.1");
        assert_eq!(found.latest_version, "0.3.0");
        assert_eq!(found.install, InstallSupport::Automatic);
        assert_eq!(found.reason, None);
        assert!(found.release_url.ends_with("/releases/tag/v0.3.0"));
        let pending = pending.unwrap();
        assert_eq!(pending.file, "Doppel-for-Claude_0.3.0_x64-setup.exe");
        assert_eq!(pending.sha256, HASH_B.to_ascii_lowercase());
        assert_eq!(pending.location, location);
        assert_eq!(*fetch.asked.lock().unwrap(), [latest_sums_url()]);
    }

    #[test]
    fn the_same_or_an_older_release_is_not_an_update() {
        for (current, latest) in [
            ("0.3.0", "0.3.0"),
            ("0.3.1", "0.3.0"),
            ("0.4.0-rc.1", "0.3.0"),
        ] {
            let fetch = fetch_with(&sums(latest));
            let (found, pending) = check(
                &fetch,
                &v(current),
                Some("_aarch64.app.zip"),
                Location::MacBundle(PathBuf::from("Doppel for Claude.app")),
            )
            .unwrap();
            assert!(!found.available, "{current} -> {latest}");
            assert!(pending.is_none());
        }
        // A prerelease is older than its release.
        let fetch = fetch_with(&sums("0.3.0"));
        let (found, _) = check(
            &fetch,
            &v("0.3.0-rc.2"),
            None,
            Location::Manual(String::new()),
        )
        .unwrap();
        assert!(found.available);
    }

    #[test]
    fn an_update_that_cannot_install_itself_says_why() {
        let fetch = fetch_with(&sums("0.3.0"));
        let (found, pending) =
            check(&fetch, &v("0.2.0"), None, Location::WindowsDir("x".into())).unwrap();
        assert!(found.available);
        assert_eq!(found.install, InstallSupport::NoBuild);
        assert!(found.reason.unwrap().contains("Build it from source"));
        assert!(pending.is_none());

        let (found, pending) = check(
            &fetch,
            &v("0.2.0"),
            Some("_aarch64.app.zip"),
            Location::Manual("a development build".to_owned()),
        )
        .unwrap();
        assert_eq!(found.install, InstallSupport::Manual);
        assert_eq!(found.reason.as_deref(), Some("a development build"));
        assert!(pending.is_none());
    }

    #[test]
    fn a_failed_lookup_is_an_error() {
        let fetch = FakeFetch::default();
        let error = check(&fetch, &v("0.2.0"), None, Location::Manual(String::new())).unwrap_err();
        assert!(
            error.starts_with("Cannot look up the latest release"),
            "{error}"
        );
    }

    fn pending_for(bytes: &[u8]) -> (FakeFetch, PendingUpdate) {
        let file = "Doppel-for-Claude_0.3.0_x64-setup.exe".to_owned();
        let dir = tempfile::tempdir().unwrap();
        let probe = dir.path().join("probe");
        fs::write(&probe, bytes).unwrap();
        let sha256 = sha256_of(&probe).unwrap();
        let mut fetch = FakeFetch::default();
        fetch
            .files
            .insert(download_url(&v("0.3.0"), &file), bytes.to_vec());
        let pending = PendingUpdate {
            version: v("0.3.0"),
            file,
            sha256,
            location: Location::WindowsDir("app".into()),
        };
        (fetch, pending)
    }

    #[test]
    fn a_download_is_kept_only_when_its_checksum_matches() {
        let (fetch, pending) = pending_for(b"the installer");
        let dir = tempfile::tempdir().unwrap();
        let phases = Mutex::new(Vec::new());
        let path = download(&fetch, &pending, dir.path(), &|p| {
            phases.lock().unwrap().push(p)
        })
        .unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"the installer");
        assert_eq!(
            *phases.lock().unwrap(),
            [UpdatePhase::Downloading, UpdatePhase::Verifying]
        );

        let mut wrong = pending.clone();
        wrong.sha256 = HASH_A.to_owned();
        let error = download(&fetch, &wrong, dir.path(), &|_| {}).unwrap_err();
        assert!(error.contains("does not match"), "{error}");
        assert!(!dir.path().join(&wrong.file).exists());
    }

    #[test]
    fn the_checksum_is_the_sha256_of_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("abc");
        fs::write(&path, b"abc").unwrap();
        assert_eq!(
            sha256_of(&path).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn tests_never_install_an_update() {
        assert!(!self_update_allowed());
        let (fetch, pending) = pending_for(b"the installer");
        let error = install(&fetch, &pending, &|_| panic!("no phase may start")).unwrap_err();
        assert!(error.contains("tests"), "{error}");
        assert!(fetch.asked.lock().unwrap().is_empty());
    }

    #[test]
    fn a_swap_replaces_the_app_or_leaves_it_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let current = dir.path().join("Doppel for Claude.app");
        let new_app = dir.path().join("stage").join("Doppel for Claude.app");
        let aside = dir.path().join("stage").join("previous.app");
        fs::create_dir_all(&current).unwrap();
        fs::write(current.join("version"), "old").unwrap();
        fs::create_dir_all(&new_app).unwrap();
        fs::write(new_app.join("version"), "new").unwrap();

        swap(&current, &new_app, &aside).unwrap();
        assert_eq!(fs::read_to_string(current.join("version")).unwrap(), "new");
        assert_eq!(fs::read_to_string(aside.join("version")).unwrap(), "old");
        assert!(!new_app.exists());

        // The new app vanished: the current one is put back.
        let aside2 = dir.path().join("stage").join("previous2.app");
        assert!(swap(&current, &new_app, &aside2).is_err());
        assert_eq!(fs::read_to_string(current.join("version")).unwrap(), "new");
        assert!(!aside2.exists());
    }

    #[test]
    fn a_swap_that_cannot_put_the_app_back_keeps_it_aside() {
        let dir = tempfile::tempdir().unwrap();
        let current = dir.path().join("Doppel for Claude.app");
        let new_app = dir.path().join("stage").join("Doppel for Claude.app");
        let aside = dir.path().join("stage").join("previous.app");
        fs::create_dir_all(&current).unwrap();
        fs::write(current.join("version"), "old").unwrap();
        fs::create_dir_all(&new_app).unwrap();

        // The first rename works; the new app and the way back both fail.
        let calls = Mutex::new(0);
        let rename = |from: &Path, to: &Path| {
            let mut n = calls.lock().unwrap();
            *n += 1;
            if *n == 1 {
                fs::rename(from, to)
            } else {
                Err(io::Error::other(format!("rename {n} failed")))
            }
        };
        match swap_with(&current, &new_app, &aside, &rename) {
            Err(SwapError::Stranded { error, restore }) => {
                assert_eq!(error.to_string(), "rename 2 failed");
                assert_eq!(restore.to_string(), "rename 3 failed");
            }
            other => panic!("expected a stranded app, got {other:?}"),
        }
        assert!(!current.exists());
        assert_eq!(fs::read_to_string(aside.join("version")).unwrap(), "old");

        // When only the new app fails, the old one is back and nothing changed.
        fs::rename(&aside, &current).unwrap();
        let calls = Mutex::new(0);
        let rename = |from: &Path, to: &Path| {
            let mut n = calls.lock().unwrap();
            *n += 1;
            if *n == 2 {
                Err(io::Error::other("rename 2 failed"))
            } else {
                fs::rename(from, to)
            }
        };
        assert!(matches!(
            swap_with(&current, &new_app, &aside, &rename),
            Err(SwapError::Unchanged(_))
        ));
        assert_eq!(fs::read_to_string(current.join("version")).unwrap(), "old");
    }

    #[test]
    fn cleanup_leaves_downloads_in_use_and_removes_the_others() {
        let base = tempfile::tempdir().unwrap();
        // A download of an update that is running (in this or another Doppel).
        let busy = DownloadDir::new_in(base.path()).unwrap();
        fs::write(
            busy.path().join("Doppel-for-Claude_0.3.0_x64-setup.exe"),
            "partial",
        )
        .unwrap();
        // A finished one whose folder stayed (the Windows installer, or a crash): its lock is free.
        let finished = base.path().join(format!("{TEMP_PREFIX}finished"));
        fs::create_dir(&finished).unwrap();
        fs::write(finished.join(IN_USE_FILE), "").unwrap();
        // One made a moment ago, before its lock file.
        let fresh = base.path().join(format!("{TEMP_PREFIX}fresh"));
        fs::create_dir(&fresh).unwrap();
        // Not ours.
        let other = base.path().join("something-else");
        fs::create_dir(&other).unwrap();

        remove_unused_downloads(base.path(), SystemTime::now());
        assert!(
            busy.path()
                .join("Doppel-for-Claude_0.3.0_x64-setup.exe")
                .exists()
        );
        assert!(!finished.exists());
        assert!(fresh.exists());
        assert!(other.exists());

        // A day later the folder without a lock file goes too; the busy one still stays.
        remove_unused_downloads(base.path(), SystemTime::now() + UNLOCKED_GRACE * 2);
        assert!(!fresh.exists());
        assert!(busy.path().exists());

        // Once its update ends, the folder is removed with it.
        let path = busy.path().to_path_buf();
        drop(busy);
        assert!(!path.exists());
    }

    #[test]
    fn sidecars_are_renamed_and_copied_back_and_cleaned_later() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = dir.path().join("doppel-launcher.exe");
        fs::write(&launcher, "launcher v1").unwrap();
        fs::write(dir.path().join("doppel-launcher.exe.old"), "older").unwrap();
        fs::write(dir.path().join("doppel-app.exe"), "app").unwrap();

        free_sidecars(dir.path()).unwrap();
        assert_eq!(fs::read_to_string(&launcher).unwrap(), "launcher v1");
        assert_eq!(
            fs::read_to_string(dir.path().join("doppel-launcher.exe.old")).unwrap(),
            "launcher v1"
        );
        // A missing sidecar is skipped, other files are left alone.
        assert!(!dir.path().join("doppel.exe").exists());
        assert!(!dir.path().join("doppel-app.exe.old").exists());

        fs::write(dir.path().join("doppel.exe.old3"), "x").unwrap();
        fs::write(dir.path().join("doppel.exe.older"), "keep").unwrap();
        remove_sidecar_leftovers(dir.path());
        assert!(launcher.exists());
        assert!(!dir.path().join("doppel-launcher.exe.old").exists());
        assert!(!dir.path().join("doppel.exe.old3").exists());
        assert!(dir.path().join("doppel.exe.older").exists());
        assert!(dir.path().join("doppel-app.exe").exists());
    }

    #[test]
    fn leftover_names_are_recognized() {
        assert!(is_sidecar_leftover("doppel.exe.old"));
        assert!(is_sidecar_leftover("doppel-launcher.exe.old12"));
        assert!(!is_sidecar_leftover("doppel.exe"));
        assert!(!is_sidecar_leftover("doppel-app.exe.old"));
        assert!(!is_sidecar_leftover("doppel.exe.oldx"));
    }
}
