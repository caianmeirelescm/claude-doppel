//! Checks run on a signed instance before it replaces the previous one.

use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use doppel_core::{Error, Result};

use super::bundle::{self, REAL_BINARY};
use super::cmd::{self, CODESIGN, LONG, SHORT};

/// `codesign --verify --deep --strict`: the seal is intact and the bundle satisfies its own requirement.
pub fn verify_bundle(app: &Path) -> Result<()> {
    cmd::run_ok(
        "verifying the signature",
        CODESIGN,
        [
            "--verify".as_ref(),
            "--deep".as_ref(),
            "--strict".as_ref(),
            app.as_os_str(),
        ],
        LONG,
    )
    .map(|_| ())
}

/// The designated requirement of the signed bundle.
pub fn designated_requirement(app: &Path) -> Result<String> {
    let out = cmd::run_ok(
        "reading the designated requirement",
        CODESIGN,
        ["-d".as_ref(), "-r-".as_ref(), app.as_os_str()],
        SHORT,
    )?;
    parse_designated_requirement(&out.combined_text()).ok_or_else(|| {
        Error::Platform(format!(
            "no designated requirement found for {}",
            app.display()
        ))
    })
}

/// Extracts the text after `designated => ` from `codesign -d -r-` output.
pub fn parse_designated_requirement(output: &str) -> Option<String> {
    output
        .lines()
        .find_map(|line| line.strip_prefix("designated => "))
        .map(|requirement| requirement.trim().to_owned())
        .filter(|requirement| !requirement.is_empty())
}

/// `codesign -v -R=<designated requirement of the bundle> Claude-bin`.
///
/// This is what makes macOS keep the privacy (TCC) permissions of an instance: the process that really runs must
/// satisfy the requirement of the bundle, which only holds when both use the same identifier and identity.
pub fn verify_real_binary(app: &Path) -> Result<()> {
    let requirement = designated_requirement(app)?;
    let binary = bundle::macos_binary(app, REAL_BINARY);
    cmd::run_ok(
        "checking that Claude-bin satisfies the bundle requirement",
        CODESIGN,
        [
            "-v".as_ref(),
            format!("-R={requirement}").as_ref(),
            binary.as_os_str(),
        ],
        SHORT,
    )
    .map(|_| ())
}

/// Executables of an instance that must be accepted by the kernel: `Claude-bin` and the Electron helpers.
pub fn executables(app: &Path) -> Vec<PathBuf> {
    let mut found = vec![bundle::macos_binary(app, REAL_BINARY)];
    let frameworks = app.join("Contents").join("Frameworks");
    if let Ok(entries) = std::fs::read_dir(&frameworks) {
        let mut helpers: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok())
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let stem = name.strip_suffix(".app")?.to_owned();
                stem.starts_with("Claude Helper")
                    .then(|| entry.path().join("Contents").join("MacOS").join(stem))
            })
            .filter(|path| path.is_file())
            .collect();
        helpers.sort();
        found.extend(helpers);
    }
    found
}

/// Starts `binary` as a bare Chromium subprocess and reports whether the kernel (AMFI) killed it.
///
/// `--type=utility` never reaches the app: Chromium aborts on an IPC check right away (exit 133/134), whereas a
/// rejected signature or entitlement set ends in SIGKILL. The process gets its own temporary data dir *and*
/// `HOME`, so nothing it might touch is the user's real Claude data, and only this child is ever killed.
pub fn amfi_smoke(binary: &Path, scratch: &Path) -> Result<()> {
    const TIMEOUT: Duration = Duration::from_secs(15);
    let data_dir = scratch.join("smoke-data");
    let home = scratch.join("smoke-home");
    std::fs::create_dir_all(&data_dir).map_err(|e| Error::io(&data_dir, e))?;
    std::fs::create_dir_all(&home).map_err(|e| Error::io(&home, e))?;

    let mut data_flag = std::ffi::OsString::from("--user-data-dir=");
    data_flag.push(&data_dir);
    let mut child = Command::new(binary)
        .arg("--type=utility")
        .arg(data_flag)
        .env_clear()
        .env("HOME", &home)
        .env("TMPDIR", scratch)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| Error::io(binary, e))?;

    let deadline = Instant::now() + TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return if status.signal() == Some(libc::SIGKILL) {
                    Err(Error::Platform(format!(
                        "{} was killed at launch (AMFI rejected its signature or entitlements)",
                        binary.display()
                    )))
                } else {
                    Ok(())
                };
            }
            // Still running after the timeout: certainly not killed by the kernel.
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(e) => return Err(Error::io(binary, e)),
        }
    }
}

/// Runs [`amfi_smoke`] on every executable returned by [`executables`].
pub fn amfi_smoke_all(app: &Path, scratch: &Path) -> Result<()> {
    for binary in executables(app) {
        amfi_smoke(&binary, scratch)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn designated_requirement_is_found_in_codesign_output() {
        let output = "Executable=/x/Claude\ndesignated => identifier \"com.example.app\" and certificate leaf = H\"ABCDEF\"\n";
        assert_eq!(
            parse_designated_requirement(output).as_deref(),
            Some("identifier \"com.example.app\" and certificate leaf = H\"ABCDEF\"")
        );
        assert_eq!(parse_designated_requirement("nothing here"), None);
        assert_eq!(parse_designated_requirement("designated => \n"), None);
    }

    #[test]
    fn executables_lists_claude_bin_then_the_helpers() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("X.app");
        for helper in ["Claude Helper", "Claude Helper (GPU)", "Squirrel"] {
            let macos = app.join(format!("Contents/Frameworks/{helper}.app/Contents/MacOS"));
            std::fs::create_dir_all(&macos).unwrap();
            std::fs::write(macos.join(helper), "x").unwrap();
        }
        let found = executables(&app);
        let names: Vec<_> = found
            .iter()
            .map(|p| p.file_name().unwrap().to_str().unwrap().to_owned())
            .collect();
        assert_eq!(names[0], "Claude-bin");
        let mut helpers = names[1..].to_vec();
        helpers.sort();
        assert_eq!(helpers, ["Claude Helper", "Claude Helper (GPU)"]);
    }

    #[test]
    fn smoke_reports_a_process_killed_by_sigkill() {
        // A shell that kills itself with SIGKILL stands in for an AMFI rejection.
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("victim");
        std::fs::write(&script, "#!/bin/sh\nkill -9 $$\n").unwrap();
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let err = amfi_smoke(&script, dir.path()).unwrap_err();
        assert!(err.to_string().contains("killed at launch"), "{err}");
    }

    #[test]
    fn smoke_accepts_a_process_that_exits_on_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fine");
        std::fs::write(&script, "#!/bin/sh\nexit 133\n").unwrap();
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        amfi_smoke(&script, dir.path()).unwrap();
    }
}
