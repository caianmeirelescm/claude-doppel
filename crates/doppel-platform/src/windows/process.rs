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

use super::package::{claude_exe_family, is_claude_exe};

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

/// The lowercase name and the value of a switch. Chromium takes `--x`, `-x` and `/x` on Windows, and ignores white
/// space around an argument.
pub(super) fn switch(arg: &str) -> Option<(String, &str)> {
    let arg = arg.trim();
    let body = ["--", "-", "/"].iter().find_map(|p| arg.strip_prefix(p))?;
    let (name, value) = body.split_once('=').unwrap_or((body, ""));
    Some((name.to_ascii_lowercase(), value))
}

/// The profile of a main process from its arguments (without the executable); `None` for a child process. Nothing
/// after `--` is a switch, and the last `--user-data-dir` wins, as in Chromium.
pub(super) fn profile_of(args: &[OsString]) -> Option<Profile> {
    let mut profile = Profile::Official;
    for arg in args {
        let text = arg.to_string_lossy();
        let text = text.trim();
        if text == "--" {
            break;
        }
        let Some((name, value)) = switch(text) else {
            continue;
        };
        match name.as_str() {
            "type" => return None,
            "user-data-dir" if !value.is_empty() => profile = Profile::Dir(PathBuf::from(value)),
            _ => {}
        }
    }
    Some(profile)
}

/// A main process of Claude.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MainProcess {
    pub pid: u32,
    pub profile: Profile,
    /// The package family of its executable (the site download or the Microsoft Store).
    pub family: String,
}

/// The main processes of Claude, with their profiles. Only executables below `root`, when there is one.
pub(super) fn main_processes(root: Option<&Path>) -> Vec<MainProcess> {
    let mut system = System::new();
    let kind = ProcessRefreshKind::nothing()
        .with_exe(UpdateKind::Always)
        .with_cmd(UpdateKind::Always);
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    let is_claude = |process: &sysinfo::Process| {
        process.exe().is_some_and(|exe| {
            is_claude_exe(exe)
                && root.is_none_or(|root| exe.ancestors().any(|folder| same_dir(folder, root)))
        })
    };
    system
        .processes()
        .iter()
        .filter_map(|(pid, process)| {
            // Without a command line (a process of another user) nothing is known about the profile. A child of
            // Claude with no folder of its own (its executable run as Node, for example) is not one. The parent must be the older
            // one: its id may have been taken by something else since.
            let is_child = process
                .parent()
                .and_then(|parent| system.process(parent))
                .is_some_and(|parent| {
                    is_claude(parent) && parent.start_time() <= process.start_time()
                });
            if !is_claude(process) || process.cmd().is_empty() {
                return None;
            }
            let profile = profile_of(&process.cmd()[1..])?;
            if is_child && profile == Profile::Official {
                return None;
            }
            let family = claude_exe_family(process.exe()?)?;
            Some(MainProcess {
                pid: pid.as_u32(),
                profile,
                family,
            })
        })
        .collect()
}

/// The main processes of one data folder.
pub(super) fn of_data_dir(root: Option<&Path>, data_dir: &Path) -> Vec<u32> {
    main_processes(root)
        .into_iter()
        .filter(|p| matches!(&p.profile, Profile::Dir(dir) if same_dir(dir, data_dir)))
        .map(|p| p.pid)
        .collect()
}

/// The processes of `processes` on the official profile; of `family` only, when one is given.
pub(super) fn official_of(processes: Vec<MainProcess>, family: Option<&str>) -> Vec<u32> {
    processes
        .into_iter()
        .filter(|p| {
            p.profile == Profile::Official
                && family.is_none_or(|f| p.family.eq_ignore_ascii_case(f))
        })
        .map(|p| p.pid)
        .collect()
}

/// Whether the lock of the profile is held: Chromium keeps `lockfile` open for writing, sharing at most reads, while
/// it runs. Only a probe that asks to write is refused by that.
pub(super) fn is_profile_locked(data_dir: &Path) -> bool {
    const SHARE_ALL: u32 = 7;
    OpenOptions::new()
        .write(true)
        .share_mode(SHARE_ALL)
        .open(data_dir.join("lockfile"))
        .is_err_and(|e| e.raw_os_error() == Some(ERROR_SHARING_VIOLATION))
}

pub(super) struct Process(HANDLE);

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

impl Process {
    pub(super) fn open(pid: u32) -> Option<Self> {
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

    pub(super) fn has_exited(&self) -> bool {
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
    if opened.len() < pids.len() && still_ours().iter().any(|pid| !is_open(&opened, *pid)) {
        return Err(cannot_quit(name));
    }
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

fn is_open(opened: &[(u32, Process)], pid: u32) -> bool {
    opened.iter().any(|(open, _)| *open == pid)
}

/// The error for something that keeps running.
pub(super) fn cannot_quit(name: &str) -> Error {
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

    const FILE_SHARE_READ: u32 = 1;

    fn profile(args: &[&str]) -> Option<Profile> {
        profile_of(&args.iter().map(OsString::from).collect::<Vec<_>>())
    }

    #[test]
    fn the_official_processes_can_be_limited_to_one_edition() {
        const SITE: &str = "Claude_pzs8sxrjxfjjc";
        const STORE: &str = "AnthropicPBC.Claude_fnn82j28hfe8t";
        let main = |pid, profile, family: &str| MainProcess {
            pid,
            profile,
            family: family.to_owned(),
        };
        let all = || {
            vec![
                main(1, Profile::Official, SITE),
                main(2, Profile::Official, STORE),
                main(3, Profile::Dir(PathBuf::from(r"C:\data\work")), STORE),
            ]
        };
        // Sign-in closes every official app; an instance is never one.
        assert_eq!(official_of(all(), None), [1, 2]);
        // The card closes only the edition it shows, whatever the case of the family.
        assert_eq!(official_of(all(), Some(STORE)), [2]);
        assert_eq!(official_of(all(), Some(&SITE.to_uppercase())), [1]);
        // Only the other edition runs: the shown one is not running.
        let only_site = vec![main(1, Profile::Official, SITE)];
        assert!(official_of(only_site, Some(STORE)).is_empty());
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
        assert_eq!(profile(&[" /user-data-dir=x"]), dir("x"));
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
        for share in [0, FILE_SHARE_READ] {
            let held = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .share_mode(share)
                .open(&path)
                .unwrap();
            assert!(is_profile_locked(tmp.path()), "share {share}");
            drop(held);
        }
        assert!(!is_profile_locked(tmp.path()), "left behind by a crash");
    }

    #[test]
    fn quitting_nothing_is_fine_and_a_replaced_process_is_left_alone() {
        quit(&[], QuitMode::Ask, "Work", Vec::new).unwrap();
        // This very process is open, but no longer one of the profile.
        quit(&[std::process::id()], QuitMode::Ask, "Work", Vec::new).unwrap();
    }
}
