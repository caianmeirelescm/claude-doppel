//! The launcher as the target of an instance's shortcut: `doppel-launcher --instance <uuid> [Claude arguments]`.
//!
//! It starts the installed Claude on the data folder of the instance, and never without one: that would open the
//! account of the official app. There is nothing to rebuild when Claude updates, so nothing is checked.
//! Then it stays until that Claude ends, to give its windows their own taskbar button.
//!
//! Test hooks: `DOPPEL_DRY_RUN=1` prints the decision instead of starting anything, `DOPPEL_TEST_NO_UI=1` prints errors
//! instead of showing them, `DOPPEL_TEST_ROOT` keeps the backend below a folder, `DOPPEL_HOME` is the store folder.

use std::ffi::{OsStr, OsString};
use std::process::ExitCode;

use doppel_core::{Instance, Store};
use doppel_platform::windows::{INSTANCE_FLAG, WindowsPlatform};
use uuid::Uuid;

use crate::strings;

/// Splits the instance of the shortcut from the arguments meant for Claude.
fn parse(args: &[OsString]) -> Option<(Uuid, &[OsString])> {
    let [flag, id, rest @ ..] = args else {
        return None;
    };
    let id = id.to_str().and_then(|id| Uuid::parse_str(id).ok())?;
    (flag == INSTANCE_FLAG).then_some((id, rest))
}

fn is_on(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|v| !v.is_empty() && v != OsStr::new("0"))
}

/// Opens the instance named by `args`.
pub fn run(args: Vec<OsString>) -> ExitCode {
    let Some((id, rest)) = parse(&args) else {
        return fail(strings::NO_INSTANCE);
    };
    match open(id, rest) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => fail(&message),
    }
}

fn open(id: Uuid, rest: &[OsString]) -> Result<(), String> {
    // First: where Windows redirects AppData the store would look empty.
    let platform = WindowsPlatform::new().map_err(|e| e.to_string())?;
    let store = Store::open().map_err(|e| e.to_string())?;
    let data = store.load().map_err(|e| e.to_string())?;
    let instance: &Instance = data
        .instances
        .iter()
        .find(|i| i.id == id)
        .ok_or_else(|| strings::NOT_REGISTERED.to_owned())?;
    let platform = platform.preferred_family(data.settings.base_package_family.clone());
    if is_on("DOPPEL_DRY_RUN") {
        let package = platform.package().map_err(|e| e.to_string())?;
        println!(
            "launch {} --user-data-dir={}",
            package.exe().display(),
            instance.data_dir.display()
        );
        return Ok(());
    }
    platform
        .start_claude(instance, rest)
        .map_err(|e| e.to_string())?;
    platform.attend(instance);
    Ok(())
}

fn fail(message: &str) -> ExitCode {
    if is_on("DOPPEL_TEST_NO_UI") || is_on("DOPPEL_DRY_RUN") {
        eprintln!("{message}");
    } else {
        show(message);
    }
    ExitCode::FAILURE
}

fn show(message: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    use windows::core::HSTRING;
    // SAFETY: both strings outlive the call, which needs no owner window.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(message),
            &HSTRING::from(strings::NOTICE_TITLE),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_instance_comes_first_and_the_rest_is_for_claude() {
        let args = |list: &[&str]| list.iter().map(OsString::from).collect::<Vec<_>>();
        let id = Uuid::from_u128(7);
        let list = args(&[INSTANCE_FLAG, &id.to_string(), "--", "x"]);
        assert_eq!(parse(&list), Some((id, &list[2..])));
        for wrong in [
            args(&[]),
            args(&[INSTANCE_FLAG]),
            args(&[INSTANCE_FLAG, "nope"]),
            args(&["--other", &id.to_string()]),
        ] {
            assert_eq!(parse(&wrong), None);
        }
    }
}
