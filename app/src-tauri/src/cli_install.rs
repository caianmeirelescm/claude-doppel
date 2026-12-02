//! "Install the `doppel` command in the terminal": a symlink `~/.local/bin/doppel` that points at the `doppel`
//! binary inside this app (`Doppel for Claude.app/Contents/MacOS/doppel`).
//!
//! This is GUI-only on purpose. The command line tool cannot install itself, because the link would point at the
//! link's own caller. The functions here take the folder and the target as parameters, so the tests run on temporary
//! folders and never touch the real `~/.local/bin`.
//!
//! Rules:
//!
//! * the folder is created when it is missing;
//! * a regular file (or folder) named `doppel` is never overwritten;
//! * a symlink that points somewhere else (another copy of the app, an old build) is only replaced when the caller
//!   asks for it (`replace`), and the replacement is atomic (a temporary link renamed over the old one);
//! * removing only removes a symlink that points at this app, or a dangling one.

use std::ffi::OsStr;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::error::{ApiError, ApiResult};
use crate::state::sidecar_path;

/// The name of the command and of the link.
pub const COMMAND_NAME: &str = "doppel";

/// How long to wait for the login shell when asking it for `PATH`.
const SHELL_TIMEOUT: Duration = Duration::from_secs(3);

/// Marks the line that carries `PATH` in the output of the login shell (startup files may print other things).
const PATH_MARKER: &str = "__DOPPEL_PATH__";

/// What the link `<bin dir>/doppel` is right now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LinkState {
    /// Nothing is there.
    NotInstalled,
    /// A symlink to this app's `doppel`.
    Installed,
    /// A symlink to something else. `target` is where it points.
    PointsElsewhere {
        /// The link's destination, as written in the link.
        target: String,
    },
    /// A regular file or a folder: never touched by Doppel.
    Blocked,
}

/// What the Settings page shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CliInstallStatus {
    /// Whether this copy of the app can install the command (it ships `doppel` and runs from a stable place).
    pub available: bool,
    /// Why it cannot, in plain words.
    pub unavailable_reason: Option<String>,
    /// The link, written with `~` for the home folder.
    pub link_path: String,
    /// The folder of the link, written with `~`.
    pub bin_dir: String,
    /// The `doppel` binary inside the app, when there is one.
    pub target: Option<String>,
    /// What is at the link path.
    pub link: LinkState,
    /// Whether `bin_dir` is on the `PATH` of the user's login shell (best effort).
    pub on_path: bool,
}

/// What an install did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallOutcome {
    /// A new link was created.
    Created,
    /// An old link was replaced.
    Replaced,
    /// The link was already right.
    AlreadyInstalled,
}

/// The place where the link goes: `~/.local/bin`.
#[must_use]
pub fn default_bin_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty())?;
    Some(PathBuf::from(home).join(".local").join("bin"))
}

/// The `doppel` binary that ships inside this app, or why there is none.
pub fn app_target() -> Result<PathBuf, String> {
    let target = sidecar_path(COMMAND_NAME).ok_or_else(|| {
        "This copy of Doppel for Claude does not include the command line tool (it is a development build). \
         Use the app from the installer or from `pnpm -C app tauri build`."
            .to_string()
    })?;
    check_stable_location(&target)?;
    Ok(target)
}

/// Rejects places where the app does not stay: a mounted disk image and the temporary folder macOS uses when it
/// runs a downloaded app without moving it ("App Translocation").
fn check_stable_location(target: &Path) -> Result<(), String> {
    let moved = target
        .components()
        .any(|c| c.as_os_str() == OsStr::new("AppTranslocation"))
        || target.starts_with("/Volumes");
    if moved {
        return Err(
            "Doppel for Claude is running from a disk image or a temporary location. Move it to your Applications \
             folder, open it from there, and try again."
                .to_string(),
        );
    }
    Ok(())
}

/// Reads what is at `link` and compares it with `target`.
///
/// # Errors
///
/// Returns the I/O error when the link path cannot be inspected for a reason other than not existing.
pub fn inspect_link(link: &Path, target: &Path) -> io::Result<LinkState> {
    let meta = match std::fs::symlink_metadata(link) {
        Ok(meta) => meta,
        // A file where the folder should be (`NotADirectory`) means nothing is installed either; creating the
        // folder then fails with its own clear message.
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(LinkState::NotInstalled);
        }
        Err(e) => return Err(e),
    };
    if !meta.file_type().is_symlink() {
        return Ok(LinkState::Blocked);
    }
    let destination = std::fs::read_link(link)?;
    let destination = if destination.is_relative() {
        link.parent()
            .map_or_else(|| destination.clone(), |dir| dir.join(&destination))
    } else {
        destination
    };
    if same_file(&destination, target) {
        Ok(LinkState::Installed)
    } else {
        Ok(LinkState::PointsElsewhere {
            target: destination.display().to_string(),
        })
    }
}

/// Whether two paths are the same file (compared after resolving links when both exist).
fn same_file(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

#[cfg(unix)]
fn make_symlink(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(not(unix))]
fn make_symlink(_target: &Path, _link: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "symbolic links are only supported on macOS and Linux",
    ))
}

/// Creates `<bin_dir>/doppel` pointing at `target`.
///
/// `replace` allows replacing a symlink that points elsewhere. A regular file or folder is never replaced.
///
/// # Errors
///
/// Fails with an [`ApiError`] when the link path is blocked, when a link that points elsewhere is not to be
/// replaced, or when the folder or the link cannot be created.
pub fn install_link(bin_dir: &Path, target: &Path, replace: bool) -> ApiResult<InstallOutcome> {
    let link = bin_dir.join(COMMAND_NAME);
    let state = inspect_link(&link, target)
        .map_err(|e| ApiError::failed(format!("cannot inspect {}: {e}", link.display())))?;
    match state {
        LinkState::Installed => return Ok(InstallOutcome::AlreadyInstalled),
        LinkState::Blocked => {
            return Err(ApiError::invalid(format!(
                "{} already exists and is not a link, so Doppel will not overwrite it. Move or delete it and try again.",
                link.display()
            )));
        }
        LinkState::PointsElsewhere { target: other } if !replace => {
            return Err(ApiError::invalid(format!(
                "{} is a link to {other}. Choose Replace to point it at this app instead.",
                link.display()
            )));
        }
        LinkState::PointsElsewhere { .. } | LinkState::NotInstalled => {}
    }

    std::fs::create_dir_all(bin_dir)
        .map_err(|e| ApiError::failed(format!("cannot create {}: {e}", bin_dir.display())))?;

    if matches!(state, LinkState::NotInstalled) {
        make_symlink(target, &link)
            .map_err(|e| ApiError::failed(format!("cannot create {}: {e}", link.display())))?;
        return Ok(InstallOutcome::Created);
    }

    // Replace atomically: a temporary link next to the old one, renamed over it.
    let temporary = bin_dir.join(format!(".{COMMAND_NAME}.tmp-{}", std::process::id()));
    let _ = std::fs::remove_file(&temporary);
    make_symlink(target, &temporary)
        .map_err(|e| ApiError::failed(format!("cannot create {}: {e}", temporary.display())))?;
    if let Err(e) = std::fs::rename(&temporary, &link) {
        let _ = std::fs::remove_file(&temporary);
        return Err(ApiError::failed(format!(
            "cannot replace {}: {e}",
            link.display()
        )));
    }
    Ok(InstallOutcome::Replaced)
}

/// Removes `<bin_dir>/doppel` when it is a link to `target` or a dangling link (for example to an app that was
/// moved). Anything else is left alone.
///
/// # Errors
///
/// Fails with an [`ApiError`] when the path is a regular file, or a link to a working program that is not this
/// app, or when the link cannot be removed.
pub fn remove_link(bin_dir: &Path, target: &Path) -> ApiResult<bool> {
    let link = bin_dir.join(COMMAND_NAME);
    let state = inspect_link(&link, target)
        .map_err(|e| ApiError::failed(format!("cannot inspect {}: {e}", link.display())))?;
    match state {
        LinkState::NotInstalled => Ok(false),
        LinkState::Blocked => Err(ApiError::invalid(format!(
            "{} is not a link, so Doppel will not remove it.",
            link.display()
        ))),
        LinkState::PointsElsewhere { target: other } if Path::new(&other).exists() => {
            Err(ApiError::invalid(format!(
                "{} points to {other}, not to this app, so Doppel will not remove it.",
                link.display()
            )))
        }
        LinkState::Installed | LinkState::PointsElsewhere { .. } => {
            std::fs::remove_file(&link)
                .map_err(|e| ApiError::failed(format!("cannot remove {}: {e}", link.display())))?;
            Ok(true)
        }
    }
}

/// Whether `dir` is one of the entries of a `PATH` value.
#[must_use]
pub fn path_contains(path: &OsStr, dir: &Path) -> bool {
    let wanted = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    std::env::split_paths(path).any(|entry| {
        entry == dir
            || entry
                .canonicalize()
                .map_or_else(|_| entry.clone() == wanted, |e| e == wanted)
    })
}

/// Picks the `PATH` out of the output of the login shell: the text after the last marker line.
#[must_use]
pub fn parse_shell_path(output: &str) -> Option<String> {
    output
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix(PATH_MARKER))
        .map(str::to_string)
        .filter(|path| !path.is_empty())
}

/// The `PATH` of the user's login shell (`$SHELL -l -c`), which is what a new terminal window starts from. A Finder
/// launched app has a minimal `PATH` of its own, so asking the shell is the only honest answer. Not interactive on
/// purpose: it runs `.zprofile` but not `.zshrc`, so it can miss entries that only `.zshrc` adds.
fn login_shell_path() -> Option<String> {
    let shell = std::env::var_os("SHELL").map(PathBuf::from)?;
    if !shell.is_absolute() || !shell.is_file() {
        return None;
    }
    let script = format!("printf '\\n{PATH_MARKER}%s\\n' \"$PATH\"");
    let mut child = Command::new(shell)
        .args(["-l", "-c", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stdout.read_to_string(&mut text);
        text
    });
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() < SHELL_TIMEOUT => {
                std::thread::sleep(Duration::from_millis(40));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
        }
    }
    parse_shell_path(&reader.join().ok()?)
}

/// Whether `dir` is on the `PATH` a new terminal gets (falls back to this process's own `PATH`).
fn dir_on_path(dir: &Path) -> bool {
    if let Some(path) = login_shell_path() {
        return path_contains(OsStr::new(&path), dir);
    }
    std::env::var_os("PATH").is_some_and(|path| path_contains(&path, dir))
}

/// Writes a path with `~` for the home folder.
#[must_use]
pub fn with_tilde(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// The status for the Settings page, from explicit inputs (the tests use temporary folders).
#[must_use]
pub fn status_for(
    bin_dir: &Path,
    target: Result<&Path, &str>,
    home: Option<&Path>,
    on_path: impl FnOnce() -> bool,
) -> CliInstallStatus {
    let link = bin_dir.join(COMMAND_NAME);
    let (available, unavailable_reason, target_text, state) = match target {
        Ok(target) => (
            true,
            None,
            Some(target.display().to_string()),
            inspect_link(&link, target).unwrap_or(LinkState::Blocked),
        ),
        Err(reason) => (
            false,
            Some(reason.to_string()),
            None,
            // Without a target, a link is only "somewhere else" or absent.
            match std::fs::symlink_metadata(&link) {
                Err(_) => LinkState::NotInstalled,
                Ok(meta) if meta.file_type().is_symlink() => LinkState::PointsElsewhere {
                    target: std::fs::read_link(&link)
                        .map(|t| t.display().to_string())
                        .unwrap_or_default(),
                },
                Ok(_) => LinkState::Blocked,
            },
        ),
    };
    CliInstallStatus {
        available,
        unavailable_reason,
        link_path: with_tilde(&link, home),
        bin_dir: with_tilde(bin_dir, home),
        target: target_text,
        link: state,
        on_path: on_path(),
    }
}

/// The status of the real `~/.local/bin/doppel` for this app.
pub fn current_status() -> ApiResult<CliInstallStatus> {
    let bin_dir = default_bin_dir()
        .ok_or_else(|| ApiError::failed("cannot find your home folder (HOME is not set)"))?;
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let target = app_target();
    Ok(status_for(
        &bin_dir,
        target.as_deref().map_err(String::as_str),
        home.as_deref(),
        || dir_on_path(&bin_dir),
    ))
}

/// Installs the real `~/.local/bin/doppel` link (see [`install_link`]) and returns the new status.
pub fn install_current(replace: bool) -> ApiResult<CliInstallStatus> {
    let bin_dir = default_bin_dir()
        .ok_or_else(|| ApiError::failed("cannot find your home folder (HOME is not set)"))?;
    let target = app_target().map_err(ApiError::invalid)?;
    install_link(&bin_dir, &target, replace)?;
    current_status()
}

/// Removes the real `~/.local/bin/doppel` link (see [`remove_link`]) and returns the new status.
pub fn remove_current() -> ApiResult<CliInstallStatus> {
    let bin_dir = default_bin_dir()
        .ok_or_else(|| ApiError::failed("cannot find your home folder (HOME is not set)"))?;
    // Without a target (a development build) only dangling links can be removed.
    let target = app_target().unwrap_or_else(|_| PathBuf::from("/nonexistent/doppel"));
    remove_link(&bin_dir, &target)?;
    current_status()
}

#[cfg(test)]
mod tests {
    use super::*;
    // Only the Unix tests below compare error codes.
    #[cfg(unix)]
    use crate::error::ErrorCode;

    /// A fake app: `<tmp>/Doppel for Claude.app/Contents/MacOS/doppel`.
    #[cfg(unix)]
    fn fake_app(root: &Path, name: &str) -> PathBuf {
        let dir = root.join(format!("{name}.app/Contents/MacOS"));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join(COMMAND_NAME);
        std::fs::write(&exe, "#!/bin/sh\n").unwrap();
        exe
    }

    #[test]
    fn tilde_replaces_the_home_folder_only() {
        let home = Path::new("/home/example");
        assert_eq!(
            with_tilde(Path::new("/home/example/.local/bin/doppel"), Some(home)),
            "~/.local/bin/doppel"
        );
        assert_eq!(with_tilde(home, Some(home)), "~");
        assert_eq!(
            with_tilde(Path::new("/opt/doppel"), Some(home)),
            "/opt/doppel"
        );
        assert_eq!(with_tilde(Path::new("/opt/doppel"), None), "/opt/doppel");
    }

    #[test]
    fn path_contains_matches_whole_entries() {
        // Built with the platform's own separator (`:` on Unix, `;` on Windows).
        let joined =
            std::env::join_paths(["/usr/bin", "/home/example/.local/bin", "/bin"]).unwrap();
        let path = joined.as_os_str();
        assert!(path_contains(path, Path::new("/home/example/.local/bin")));
        assert!(!path_contains(path, Path::new("/home/example/.local")));
        assert!(!path_contains(path, Path::new("/home/example/.local/bin2")));
        assert!(!path_contains(OsStr::new(""), Path::new("/x")));
    }

    #[test]
    fn the_path_is_taken_after_the_marker_despite_noise() {
        let out = "Welcome back!\nsome banner\n\n__DOPPEL_PATH__/usr/bin:/bin\n";
        assert_eq!(parse_shell_path(out).as_deref(), Some("/usr/bin:/bin"));
        assert_eq!(parse_shell_path("no marker here"), None);
        assert_eq!(parse_shell_path("__DOPPEL_PATH__\n"), None);
    }

    #[test]
    fn a_stable_location_is_required() {
        assert!(
            check_stable_location(Path::new(
                "/Applications/Doppel for Claude.app/Contents/MacOS/doppel"
            ))
            .is_ok()
        );
        assert!(
            check_stable_location(Path::new(
                "/Volumes/Doppel for Claude/Doppel for Claude.app/Contents/MacOS/doppel"
            ))
            .is_err()
        );
        assert!(check_stable_location(Path::new(
            "/private/var/folders/xx/AppTranslocation/ABC/d/Doppel for Claude.app/Contents/MacOS/doppel"
        ))
        .is_err());
    }

    #[cfg(unix)]
    mod links {
        use super::*;

        fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
            let tmp = tempfile::tempdir().unwrap();
            let target = fake_app(tmp.path(), "Doppel for Claude");
            let bin_dir = tmp.path().join("home/.local/bin");
            (tmp, bin_dir, target)
        }

        #[test]
        fn installing_creates_the_folder_and_the_link() {
            let (_tmp, bin_dir, target) = setup();
            assert!(!bin_dir.exists());

            let outcome = install_link(&bin_dir, &target, false).unwrap();

            assert_eq!(outcome, InstallOutcome::Created);
            let link = bin_dir.join("doppel");
            assert_eq!(std::fs::read_link(&link).unwrap(), target);
            assert_eq!(inspect_link(&link, &target).unwrap(), LinkState::Installed);
        }

        #[test]
        fn installing_twice_changes_nothing() {
            let (_tmp, bin_dir, target) = setup();
            install_link(&bin_dir, &target, false).unwrap();
            assert_eq!(
                install_link(&bin_dir, &target, false).unwrap(),
                InstallOutcome::AlreadyInstalled
            );
            // Also when replacing was allowed.
            assert_eq!(
                install_link(&bin_dir, &target, true).unwrap(),
                InstallOutcome::AlreadyInstalled
            );
        }

        #[test]
        fn a_regular_file_is_never_overwritten() {
            let (_tmp, bin_dir, target) = setup();
            std::fs::create_dir_all(&bin_dir).unwrap();
            let link = bin_dir.join("doppel");
            std::fs::write(&link, "my own script").unwrap();

            for replace in [false, true] {
                let error = install_link(&bin_dir, &target, replace).unwrap_err();
                assert_eq!(error.code, ErrorCode::Invalid);
                assert!(error.message.contains("will not overwrite"), "{error}");
            }
            assert_eq!(std::fs::read_to_string(&link).unwrap(), "my own script");
            assert_eq!(inspect_link(&link, &target).unwrap(), LinkState::Blocked);
        }

        #[test]
        fn a_directory_is_never_overwritten() {
            let (_tmp, bin_dir, target) = setup();
            std::fs::create_dir_all(bin_dir.join("doppel")).unwrap();
            let error = install_link(&bin_dir, &target, true).unwrap_err();
            assert_eq!(error.code, ErrorCode::Invalid);
            assert!(bin_dir.join("doppel").is_dir());
        }

        #[test]
        fn a_link_to_somewhere_else_needs_an_explicit_replace() {
            let (tmp, bin_dir, target) = setup();
            let other = fake_app(tmp.path(), "Other Copy");
            install_link(&bin_dir, &other, false).unwrap();
            let link = bin_dir.join("doppel");

            let state = inspect_link(&link, &target).unwrap();
            assert_eq!(
                state,
                LinkState::PointsElsewhere {
                    target: other.display().to_string()
                }
            );

            let error = install_link(&bin_dir, &target, false).unwrap_err();
            assert_eq!(error.code, ErrorCode::Invalid);
            assert!(error.message.contains("Replace"), "{error}");
            assert_eq!(std::fs::read_link(&link).unwrap(), other);

            let outcome = install_link(&bin_dir, &target, true).unwrap();
            assert_eq!(outcome, InstallOutcome::Replaced);
            assert_eq!(std::fs::read_link(&link).unwrap(), target);
            // No temporary link is left behind.
            let leftovers: Vec<_> = std::fs::read_dir(&bin_dir)
                .unwrap()
                .map(|e| e.unwrap().file_name())
                .collect();
            assert_eq!(leftovers, vec![OsStr::new("doppel")]);
        }

        #[test]
        fn a_relative_link_to_this_app_counts_as_installed() {
            let (_tmp, bin_dir, target) = setup();
            std::fs::create_dir_all(&bin_dir).unwrap();
            let relative = pathdiff(&target, &bin_dir);
            std::os::unix::fs::symlink(relative, bin_dir.join("doppel")).unwrap();
            assert_eq!(
                inspect_link(&bin_dir.join("doppel"), &target).unwrap(),
                LinkState::Installed
            );
        }

        /// `target` relative to `base` (both under the same temporary folder).
        fn pathdiff(target: &Path, base: &Path) -> PathBuf {
            let target = target.canonicalize().unwrap();
            let base = base.canonicalize().unwrap();
            let mut up = PathBuf::new();
            let mut common = base.clone();
            while !target.starts_with(&common) {
                common.pop();
                up.push("..");
            }
            up.join(target.strip_prefix(&common).unwrap())
        }

        #[test]
        fn a_file_where_the_folder_should_be_is_reported() {
            let (tmp, _bin_dir, target) = setup();
            let blocker = tmp.path().join("blocker");
            std::fs::write(&blocker, "x").unwrap();
            let error = install_link(&blocker.join("bin"), &target, false).unwrap_err();
            assert_eq!(error.code, ErrorCode::Failed);
            assert!(error.message.contains("cannot create"), "{error}");
        }

        #[test]
        fn removing_only_removes_our_own_link() {
            let (tmp, bin_dir, target) = setup();
            let link = bin_dir.join("doppel");

            // Nothing there.
            assert!(!remove_link(&bin_dir, &target).unwrap());

            // Our link.
            install_link(&bin_dir, &target, false).unwrap();
            assert!(remove_link(&bin_dir, &target).unwrap());
            assert!(std::fs::symlink_metadata(&link).is_err());

            // A link to another working program stays.
            let other = fake_app(tmp.path(), "Other Copy");
            install_link(&bin_dir, &other, false).unwrap();
            let error = remove_link(&bin_dir, &target).unwrap_err();
            assert_eq!(error.code, ErrorCode::Invalid);
            assert!(std::fs::symlink_metadata(&link).is_ok());
            std::fs::remove_file(&link).unwrap();

            // A dangling link (the app was moved) goes.
            std::os::unix::fs::symlink(tmp.path().join("gone/doppel"), &link).unwrap();
            assert!(remove_link(&bin_dir, &target).unwrap());

            // A regular file stays.
            std::fs::write(&link, "mine").unwrap();
            let error = remove_link(&bin_dir, &target).unwrap_err();
            assert_eq!(error.code, ErrorCode::Invalid);
            assert!(link.exists());
        }

        #[test]
        fn the_status_describes_each_state_with_tilde_paths() {
            let (tmp, bin_dir, target) = setup();
            let home = tmp.path().join("home");
            let status =
                |on_path: bool| status_for(&bin_dir, Ok(&target), Some(&home), move || on_path);

            let s = status(false);
            assert!(s.available);
            assert_eq!(s.link, LinkState::NotInstalled);
            assert_eq!(s.link_path, "~/.local/bin/doppel");
            assert_eq!(s.bin_dir, "~/.local/bin");
            assert!(!s.on_path);

            install_link(&bin_dir, &target, false).unwrap();
            let s = status(true);
            assert_eq!(s.link, LinkState::Installed);
            assert!(s.on_path);
            assert_eq!(s.target, Some(target.display().to_string()));

            let json = serde_json::to_value(&s).unwrap();
            assert_eq!(json["link"]["state"], "installed");
        }

        #[test]
        fn without_a_target_the_command_is_unavailable() {
            let (_tmp, bin_dir, _target) = setup();
            let s = status_for(&bin_dir, Err("development build"), None, || false);
            assert!(!s.available);
            assert_eq!(s.unavailable_reason.as_deref(), Some("development build"));
            assert_eq!(s.link, LinkState::NotInstalled);
            assert_eq!(s.target, None);
        }
    }
}
