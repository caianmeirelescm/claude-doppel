//! Staying with an instance while it runs, to give its windows their own taskbar button. One process per instance.

use std::thread;
use std::time::{Duration, Instant};

use doppel_core::Instance;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::core::HSTRING;

use super::WindowsPlatform;
use super::process::Process;
use super::window::{Brand, Branded};

/// How long Claude gets to show up after it was started.
const START: Duration = Duration::from_secs(60);
/// How long a Claude that ended gets to come back (it restarts itself to update).
const RESTART: Duration = Duration::from_secs(5);
/// Longer than `RESTART`, so a launcher that finds another one about to leave takes its place.
const HAND_OVER_MS: u32 = 8000;
/// Between two looks for a process (reads every command line).
const LOOK: Duration = Duration::from_millis(500);
/// Between two looks for new windows.
const TICK: Duration = Duration::from_millis(200);

/// The right to attend to an instance.
struct Turn(HANDLE);

impl Turn {
    /// `None` when another process keeps attending to it.
    fn take(instance: &Instance) -> Option<Self> {
        let name = HSTRING::from(format!(r"Local\Doppel.Resident.{}", instance.id.simple()));
        // SAFETY: the name outlives the call.
        let mutex = unsafe { CreateMutexW(None, false, &name) }.ok()?;
        // SAFETY: the handle is open.
        let result = unsafe { WaitForSingleObject(mutex, HAND_OVER_MS) };
        if result == WAIT_OBJECT_0 || result == WAIT_ABANDONED {
            return Some(Self(mutex));
        }
        // SAFETY: ours, and closed once.
        let _ = unsafe { CloseHandle(mutex) };
        None
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        // SAFETY: owned by this thread since `take`, and closed once.
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

/// The main process of the instance, waiting for it up to `limit`.
fn find(
    platform: &WindowsPlatform,
    instance: &Instance,
    limit: Duration,
) -> Option<(u32, Process)> {
    let start = Instant::now();
    loop {
        for pid in platform.processes(instance) {
            if let Some(process) = Process::open(pid) {
                return Some((pid, process));
            }
        }
        if start.elapsed() >= limit {
            return None;
        }
        thread::sleep(LOOK);
    }
}

/// Attends to `instance` until it ends.
pub(super) fn attend(platform: &WindowsPlatform, instance: &Instance, brand: &Brand) {
    let Some(_turn) = Turn::take(instance) else {
        return;
    };
    let mut limit = START;
    while let Some((pid, process)) = find(platform, instance, limit) {
        let mut branded = Branded::default();
        while !process.has_exited() {
            branded.update(pid, brand);
            thread::sleep(TICK);
        }
        limit = RESTART;
    }
}
