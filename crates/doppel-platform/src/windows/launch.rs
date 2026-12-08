//! Starting processes: the Doppel launcher, and Claude on a data folder.

use std::ffi::{OsStr, OsString};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use doppel_core::{Error, Result};
use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{
    AO_NONE, ApplicationActivationManager, IApplicationActivationManager,
};
use windows::core::HSTRING;

use super::package::Package;
use super::process::switch;
use super::shortcut::with_com;

/// `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP`. Claude attaches to a console it inherits, and Ctrl+C there would
/// end it.
const DETACHED: u32 = 0x0000_0008 | 0x0000_0200;

/// Variables that must not reach Claude. The folder of Claude Code is the instance's own, or the default one.
const REMOVED_ENV: [&str; 4] = [
    "ELECTRON_RUN_AS_NODE",
    "NODE_OPTIONS",
    "CLAUDE_CONFIG_DIR",
    "CLAUDE_USER_DATA_DIR",
];

/// How Claude is started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    /// Full arguments, the data folder first.
    pub args: Vec<OsString>,
    /// `CLAUDE_CONFIG_DIR`, if the instance has its own.
    pub config_dir: Option<PathBuf>,
}

impl Start {
    /// How the official app is started: no arguments at all, so it opens on its own profile, as from the Start menu.
    #[must_use]
    pub fn official() -> Self {
        Self {
            args: Vec::new(),
            config_dir: None,
        }
    }

    /// The arguments for `data_dir`, plus those of the caller. A data folder among them is dropped: the instance's
    /// own must be the one that counts (the last one wins in Chromium). What follows `--` is passed on as it is.
    #[must_use]
    pub fn new(data_dir: &Path, extra: &[OsString], config_dir: Option<&Path>) -> Self {
        let mut own = OsString::from("--user-data-dir=");
        own.push(data_dir);
        let mut args = vec![own];
        let mut switches = true;
        for arg in extra {
            switches &= arg.to_string_lossy().trim() != "--";
            if !(switches && is_data_dir_switch(arg)) {
                args.push(arg.clone());
            }
        }
        Self {
            args,
            config_dir: config_dir.map(Path::to_path_buf),
        }
    }
}

fn is_data_dir_switch(arg: &OsStr) -> bool {
    switch(&arg.to_string_lossy()).is_some_and(|(name, _)| name == "user-data-dir")
}

fn command(program: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(DETACHED);
    command
}

/// The execution alias of the package, which stays the same across updates.
fn alias(local: &Path, package: &Package) -> PathBuf {
    local
        .join(r"Microsoft\WindowsApps")
        .join(&package.family)
        .join("claude-desktop.exe")
}

/// Starts `program` with the arguments and environment of `start`.
pub(super) fn run(program: &Path, start: &Start) -> std::io::Result<()> {
    let mut command = command(program);
    command.args(&start.args);
    for name in REMOVED_ENV {
        command.env_remove(name);
    }
    for (name, _) in std::env::vars_os() {
        let upper = name.to_string_lossy().to_ascii_uppercase();
        if upper.starts_with("DOPPEL_") {
            command.env_remove(name);
        }
    }
    if let Some(dir) = &start.config_dir {
        command.env("CLAUDE_CONFIG_DIR", dir);
    }
    command.spawn().map(drop)
}

/// Starts Claude: through its alias, its executable, or (when both fail) the activation manager, which cannot pass an
/// environment.
pub(super) fn claude(local: &Path, package: &Package, start: &Start) -> Result<()> {
    let Err(why) = run(&alias(local, package), start) else {
        return Ok(());
    };
    if run(&package.exe(), start).is_ok() {
        return Ok(());
    }
    let failed = |why: String| Error::Platform(format!("cannot start Claude: {why}"));
    if start.config_dir.is_some() {
        return Err(failed(format!(
            "its app execution alias does not work ({why}), and an instance with its own Claude Code folder needs it. Switch \"Claude\" on in Settings > Apps > Advanced app settings > App execution aliases."
        )));
    }
    activate(package, &start.args).map_err(|e| failed(format!("{why}; {e}")))
}

/// Opens the official app: through its alias, or the activation manager, with no arguments. Never through its
/// executable: started outside its package, Claude would not get the package's identity, and with it neither the
/// folders Windows redirects for it nor its own profile.
pub(super) fn official(local: &Path, package: &Package) -> Result<()> {
    let start = Start::official();
    let Err(why) = run(&alias(local, package), &start) else {
        return Ok(());
    };
    activate(package, &start.args)
        .map_err(|e| Error::Platform(format!("cannot open Claude: {why}; {e}")))
}

/// Asks Windows to start the app of the package, as the Start menu does. It cannot pass an environment.
fn activate(package: &Package, args: &[OsString]) -> windows::core::Result<()> {
    let app_id = HSTRING::from(format!("{}!Claude", package.family));
    let arguments = HSTRING::from(join_args(args));
    with_com(|| {
        // SAFETY: plain COM use on a thread with COM initialized; the strings outlive the call.
        unsafe {
            let manager: IApplicationActivationManager =
                CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)?;
            manager.ActivateApplication(&app_id, &arguments, AO_NONE)
        }
    })
    .map(drop)
}

/// One command line for `args`, quoted by the rules of `CommandLineToArgvW`.
fn join_args(args: &[OsString]) -> OsString {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    let (quote, slash, space) = (u16::from(b'"'), u16::from(b'\\'), u16::from(b' '));
    let mut line: Vec<u16> = Vec::new();
    for arg in args {
        if !line.is_empty() {
            line.push(space);
        }
        line.push(quote);
        let mut slashes = 0;
        for unit in arg.encode_wide() {
            if unit == slash {
                slashes += 1;
            } else {
                if unit == quote {
                    line.extend(std::iter::repeat_n(slash, slashes + 1));
                }
                slashes = 0;
            }
            line.push(unit);
        }
        line.extend(std::iter::repeat_n(slash, slashes));
        line.push(quote);
    }
    OsString::from_wide(&line)
}

/// Starts the launcher of an instance.
pub(super) fn launcher(program: &Path, args: &[String]) -> Result<()> {
    command(program)
        .args(args)
        .spawn()
        .map(drop)
        .map_err(|e| Error::io(program, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(extra: &[&str]) -> Vec<String> {
        let extra: Vec<OsString> = extra.iter().map(OsString::from).collect();
        Start::new(Path::new(r"C:\d\x"), &extra, None)
            .args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn the_instance_data_dir_is_the_only_one() {
        let own = r"--user-data-dir=C:\d\x";
        assert_eq!(args(&[]), [own]);
        let others = [
            "--user-data-dir=y",
            "--USER-DATA-DIR",
            "/user-data-dir=z",
            " --user-data-dir=v",
            "-user-data-dir=w",
        ];
        assert_eq!(args(&others), [own]);
        assert_eq!(
            args(&["--flag", "--", "--user-data-dir=y"]),
            [own, "--flag", "--", "--user-data-dir=y"]
        );
    }

    #[test]
    fn the_official_app_gets_no_arguments() {
        let start = Start::official();
        assert!(start.args.is_empty());
        assert_eq!(start.config_dir, None);
        assert_eq!(join_args(&start.args), OsString::new());
    }

    #[test]
    fn joined_arguments_are_quoted() {
        let joined = |list: &[&str]| {
            let list: Vec<OsString> = list.iter().map(OsString::from).collect();
            join_args(&list).to_string_lossy().into_owned()
        };
        assert_eq!(joined(&["a", "b c"]), r#""a" "b c""#);
        assert_eq!(joined(&[r"C:\x\"]), r#""C:\x\\""#);
        assert_eq!(joined(&[r#"a"b"#, r#"a\"b"#]), r#""a\"b" "a\\\"b""#);
    }
}
