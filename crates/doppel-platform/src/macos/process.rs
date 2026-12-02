//! Running state of an instance: detect, quit, open.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use doppel_core::{Error, Result};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use super::bundle::{self, MAIN_BINARY, REAL_BINARY};
use super::cmd::{self, OPEN, OSASCRIPT, SHORT};

/// How long `quit` waits for the app to exit after asking.
const QUIT_WAIT: Duration = Duration::from_secs(15);

/// The executables whose presence in the process list means that `app` is running: the real binary, and the
/// launcher while it still shows its own dialog.
fn executables(app: &Path) -> Vec<PathBuf> {
    let mut apps = vec![app.to_path_buf()];
    if let Ok(canonical) = app.canonicalize() {
        if canonical != app {
            apps.push(canonical);
        }
    }
    apps.iter()
        .flat_map(|app| {
            [
                bundle::macos_binary(app, REAL_BINARY),
                bundle::macos_binary(app, MAIN_BINARY),
            ]
        })
        .collect()
}

/// Whether a process is running the executable of `app` (exact path match, never a name match).
pub fn is_app_running(app: &Path) -> Result<bool> {
    let wanted = executables(app);
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );
    Ok(system
        .processes()
        .values()
        .filter_map(|process| process.exe())
        .any(|exe| wanted.iter().any(|path| path == exe)))
}

/// Asks the app with this bundle id to quit and waits until it is gone.
pub fn quit_app(app: &Path, bundle_id: &str) -> Result<()> {
    // Never interpolate anything that is not a plain bundle id into the AppleScript.
    if bundle_id.is_empty()
        || !bundle_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return Err(Error::Platform(format!("invalid bundle id {bundle_id:?}")));
    }
    // `quit app id` would *start* an app that is not running, so check first.
    if !is_app_running(app)? {
        return Ok(());
    }
    let script = format!("quit app id \"{bundle_id}\"");
    cmd::run_ok(
        "asking the app to quit",
        OSASCRIPT,
        ["-e", script.as_str()],
        SHORT,
    )?;

    let deadline = Instant::now() + QUIT_WAIT;
    while Instant::now() < deadline {
        if !is_app_running(app)? {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(250));
    }
    Err(Error::Platform(format!(
        "{} did not quit within {} seconds",
        app.display(),
        QUIT_WAIT.as_secs()
    )))
}

/// `open -a <app>`.
pub fn open_app(app: &Path) -> Result<()> {
    open_app_with_env(app, &[])
}

/// `open --env NAME=value ... -a <app>`: opens the app with extra environment variables (macOS 13 and later,
/// the minimum version of Doppel). They only apply to this launch.
pub fn open_app_with_env(app: &Path, env: &[(&str, &str)]) -> Result<()> {
    if !app.is_dir() {
        return Err(Error::Platform(format!("{} does not exist", app.display())));
    }
    cmd::run_ok("opening the app", OPEN, open_args(app, env), SHORT).map(|_| ())
}

/// The arguments of `open` for [`open_app_with_env`].
fn open_args(app: &Path, env: &[(&str, &str)]) -> Vec<OsString> {
    let mut args = Vec::new();
    for (name, value) in env {
        args.push(OsString::from("--env"));
        args.push(OsString::from(format!("{name}={value}")));
    }
    args.push(OsString::from("-a"));
    args.push(app.as_os_str().to_owned());
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_app_is_not_running() {
        assert!(!is_app_running(Path::new("/definitely/not/here/X.app")).unwrap());
    }

    #[test]
    fn a_process_is_matched_by_its_exact_executable_path() {
        // Copy `sleep` to `<app>/Contents/MacOS/Claude-bin` and run it: a stand-in for a running instance.
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().canonicalize().unwrap().join("Fake.app");
        let macos = app.join("Contents/MacOS");
        std::fs::create_dir_all(&macos).unwrap();
        let fake = macos.join("Claude-bin");
        std::fs::copy("/bin/sleep", &fake).unwrap();
        assert!(!is_app_running(&app).unwrap());

        let mut child = std::process::Command::new(&fake).arg("30").spawn().unwrap();
        // Give the kernel a moment to report the new process.
        let mut running = false;
        for _ in 0..40 {
            if is_app_running(&app).unwrap() {
                running = true;
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let other = dir.path().join("Other.app");
        let other_running = is_app_running(&other).unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(running, "the copied binary should be seen as running");
        assert!(!other_running, "a different app path must not match");
        assert!(!is_app_running(&app).unwrap());
    }

    #[test]
    fn quit_rejects_ids_that_could_inject_applescript() {
        let app = Path::new("/nonexistent/X.app");
        for bad in ["", "a\" to quit", "x y", "a;b"] {
            assert!(quit_app(app, bad).is_err(), "{bad:?}");
        }
        // A valid id for an app that is not running is a no-op (and never starts anything).
        quit_app(app, "com.example.not-running").unwrap();
    }

    #[test]
    fn open_passes_the_environment_before_the_app() {
        let args = open_args(
            Path::new("/x/Work.app"),
            &[("DOPPEL_SKIP_UPDATE_CHECK", "1")],
        );
        assert_eq!(
            args,
            ["--env", "DOPPEL_SKIP_UPDATE_CHECK=1", "-a", "/x/Work.app"]
        );
        assert_eq!(
            open_args(Path::new("/x/Work.app"), &[]),
            ["-a", "/x/Work.app"]
        );
    }

    #[test]
    fn open_refuses_a_missing_app() {
        assert!(open_app(Path::new("/definitely/not/here/X.app")).is_err());
    }
}
