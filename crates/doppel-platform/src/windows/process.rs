//! Which Claude processes run, on which data folder, and asking them to quit.

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use doppel_core::paths::same_dir;
use doppel_core::{Error, QuitMode, Result};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::System::RestartManager::{
    RM_UNIQUE_PROCESS, RmEndSession, RmForceShutdown, RmRegisterResources, RmShutdown,
    RmStartSession,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    WaitForSingleObject,
};
use windows::core::PWSTR;

use super::package::is_claude_exe;

/// How long a process gets to quit.
const QUIT_TIMEOUT: Duration = Duration::from_secs(15);
const ERROR_SHARING_VIOLATION: i32 = 32;

/// The data folder a Claude main process was started with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Profile {
    /// No `--user-data-dir`: the official profile.
    Official,
    /// An explicit folder.
    Dir(PathBuf),
}

/// The profile of a main process from its arguments (without the executable); `None` for a child process. Nothing
/// after `--` is a switch, and the last `--user-data-dir` wins, as in Chromium.
pub(super) fn profile_of(args: &[OsString]) -> Option<Profile> {
    let mut profile = Profile::Official;
    for arg in args {
        let text = arg.to_string_lossy();
        if text == "--" {
            break;
        }
        let (name, value) = text.split_once('=').unwrap_or((&text, ""));
        match name.to_ascii_lowercase().as_str() {
            "--type" => return None,
            "--user-data-dir" if !value.is_empty() => profile = Profile::Dir(PathBuf::from(value)),
            _ => {}
        }
    }
    Some(profile)
}

/// The main processes of Claude, with their profiles. Only executables below `root`, when there is one.
pub(super) fn main_processes(root: Option<&Path>) -> Vec<(u32, Profile)> {
    let mut system = System::new();
    let kind = ProcessRefreshKind::nothing()
        .with_exe(UpdateKind::Always)
        .with_cmd(UpdateKind::Always);
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    system
        .processes()
        .iter()
        .filter_map(|(pid, process)| {
            let exe = process.exe()?;
            let ours = is_claude_exe(exe)
                && root.is_none_or(|root| exe.ancestors().any(|folder| same_dir(folder, root)));
            // Without a command line (a process of another user) nothing is known about the profile.
            if !ours || process.cmd().is_empty() {
                return None;
            }
            Some((pid.as_u32(), profile_of(&process.cmd()[1..])?))
        })
        .collect()
}

/// The main processes of one data folder.
pub(super) fn of_data_dir(root: Option<&Path>, data_dir: &Path) -> Vec<u32> {
    main_processes(root)
        .into_iter()
        .filter(|(_, profile)| matches!(profile, Profile::Dir(dir) if same_dir(dir, data_dir)))
        .map(|(pid, _)| pid)
        .collect()
}

/// Whether the lock of the profile is held: Chromium keeps `lockfile` open without sharing while it runs.
pub(super) fn is_profile_locked(data_dir: &Path) -> bool {
    const SHARE_ALL: u32 = 7;
    OpenOptions::new()
        .read(true)
        .share_mode(SHARE_ALL)
        .open(data_dir.join("lockfile"))
        .is_err_and(|e| e.raw_os_error() == Some(ERROR_SHARING_VIOLATION))
}

struct Process(HANDLE);

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

impl Process {
    fn open(pid: u32) -> Option<Self> {
        let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
        // SAFETY: no pointers are passed.
        unsafe { OpenProcess(access, false, pid) }.ok().map(Self)
    }

    fn start_time(&self) -> Option<FILETIME> {
        let (mut start, mut exit, mut kernel, mut user) = Default::default();
        // SAFETY: the handle is open and all four outputs are valid.
        unsafe {
            GetProcessTimes(
                self.0,
                &raw mut start,
                &raw mut exit,
                &raw mut kernel,
                &raw mut user,
            )
        }
        .ok()
        .map(|()| start)
    }

    fn has_exited(&self) -> bool {
        // SAFETY: the handle is open.
        unsafe { WaitForSingleObject(self.0, 0) }.0 == 0
    }
}

/// Quits these processes through the Restart Manager, by process id and start time (never by file, which would
/// reach every instance), and waits for them. `still_ours` is asked once more with the processes held open.
pub(super) fn quit(
    pids: &[u32],
    mode: QuitMode,
    name: &str,
    still_ours: impl Fn() -> Vec<u32>,
) -> Result<()> {
    let opened: Vec<(u32, Process)> = pids
        .iter()
        .filter_map(|pid| Some((*pid, Process::open(*pid)?)))
        .collect();
    // With the handles open the ids cannot be reused; only what is still a process of this profile is quit.
    let current = still_ours();
    let targets: Vec<RM_UNIQUE_PROCESS> = opened
        .iter()
        .filter(|(pid, _)| current.contains(pid))
        .filter_map(|(pid, process)| {
            Some(RM_UNIQUE_PROCESS {
                dwProcessId: *pid,
                ProcessStartTime: process.start_time()?,
            })
        })
        .collect();
    if targets.is_empty() {
        return if current.is_empty() {
            Ok(())
        } else {
            Err(cannot_quit(name))
        };
    }
    shut_down(&targets, mode)?;
    let deadline = Instant::now() + QUIT_TIMEOUT;
    while !opened.iter().all(|(_, process)| process.has_exited()) {
        if Instant::now() >= deadline {
            return Err(cannot_quit(name));
        }
        thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

fn cannot_quit(name: &str) -> Error {
    Error::Platform(format!(
        "{name} did not quit. Quit it from its icon next to the clock (the system tray) and try again."
    ))
}

fn shut_down(targets: &[RM_UNIQUE_PROCESS], mode: QuitMode) -> Result<()> {
    const KEY_LENGTH: usize = 33;
    let check = |code: u32| match code {
        0 => Ok(()),
        code => Err(Error::Platform(format!(
            "the Restart Manager could not close the app (error {code})"
        ))),
    };
    let mut session = 0u32;
    let mut key = [0u16; KEY_LENGTH];
    // SAFETY: the key buffer has the size the API asks for.
    check(unsafe { RmStartSession(&raw mut session, None, PWSTR(key.as_mut_ptr())) }.0)?;
    let flags = match mode {
        QuitMode::Ask => 0,
        QuitMode::Force => RmForceShutdown.0 as u32,
    };
    // SAFETY: the session is open and the slice outlives the call.
    let result = check(unsafe { RmRegisterResources(session, None, Some(targets), None) }.0)
        // SAFETY: the session is open; no callback is passed.
        .and_then(|()| check(unsafe { RmShutdown(session, flags, None) }.0));
    // SAFETY: the session is ours and ended once.
    let _ = unsafe { RmEndSession(session) };
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(args: &[&str]) -> Option<Profile> {
        profile_of(&args.iter().map(OsString::from).collect::<Vec<_>>())
    }

    #[test]
    fn the_profile_is_read_from_the_whole_argument() {
        let dir = |d: &str| Some(Profile::Dir(PathBuf::from(d)));
        assert_eq!(profile(&[]), Some(Profile::Official));
        assert_eq!(profile(&[r"--user-data-dir=C:\a b"]), dir(r"C:\a b"));
        assert_eq!(
            profile(&["--user-data-dir=x", "--USER-DATA-DIR=y"]),
            dir("y")
        );
        assert_eq!(
            profile(&["--", "--user-data-dir=x"]),
            Some(Profile::Official)
        );
        assert_eq!(profile(&["--type=gpu-process", "--user-data-dir=x"]), None);
        assert_eq!(
            profile(&["--note=--user-data-dir=x"]),
            Some(Profile::Official)
        );
    }

    #[test]
    fn a_lockfile_counts_only_while_it_is_held() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(!is_profile_locked(tmp.path()), "no file");
        let path = tmp.path().join("lockfile");
        let held = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        assert!(is_profile_locked(tmp.path()));
        drop(held);
        assert!(!is_profile_locked(tmp.path()), "left behind by a crash");
    }

    #[test]
    fn quitting_nothing_is_fine_and_a_replaced_process_is_left_alone() {
        quit(&[], QuitMode::Ask, "Work", Vec::new).unwrap();
        // This very process is open, but no longer one of the profile.
        quit(&[std::process::id()], QuitMode::Ask, "Work", Vec::new).unwrap();
    }
}
