//! The "install the `doppel` command" feature on Windows: the folder of this app on the user's `PATH`
//! (`HKCU\Environment`). There is no link: Windows has no symbolic links for everybody.
//!
//! Only a click changes it. Other entries stay as they are written, and the kind of the value is kept, so entries with
//! `%VARIABLES%` go on working. A value that is not text is never touched. The functions on text are what the tests
//! cover; no test reads or writes the registry.

use std::path::Path;

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
};
use windows::core::w;
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_EXPAND_SZ, REG_SZ, RegType};
use winreg::types::FromRegValue;

use crate::cli_install::{CliInstallStatus, LinkState, app_target};
use crate::error::{ApiError, ApiResult};

const KEY: &str = "Environment";
const VALUE: &str = "Path";

fn same_entry(entry: &str, dir: &str) -> bool {
    let clean = |text: &str| {
        text.trim()
            .trim_matches('"')
            .trim_end_matches(['\\', '/'])
            .replace('/', "\\")
            .to_lowercase()
    };
    clean(entry) == clean(dir)
}

fn has(path: &str, dir: &str) -> bool {
    path.split(';').any(|entry| same_entry(entry, dir))
}

/// `path` with `dir` at the end; `None` when it is there already.
fn with(path: &str, dir: &str) -> Option<String> {
    if has(path, dir) {
        return None;
    }
    let separator = if path.is_empty() || path.ends_with(';') {
        ""
    } else {
        ";"
    };
    Some(format!("{path}{separator}{dir}"))
}

/// `path` without `dir`; `None` when it is not there.
fn without(path: &str, dir: &str) -> Option<String> {
    has(path, dir).then(|| {
        path.split(';')
            .filter(|entry| !same_entry(entry, dir))
            .collect::<Vec<_>>()
            .join(";")
    })
}

fn failed(e: &std::io::Error) -> ApiError {
    ApiError::failed(format!("cannot change your PATH: {e}"))
}

/// The user's `PATH` as it is written, and its kind.
fn read(key: &RegKey) -> ApiResult<(String, RegType)> {
    match key.get_raw_value(VALUE) {
        Ok(value) if matches!(value.vtype, REG_SZ | REG_EXPAND_SZ) => {
            let text = String::from_reg_value(&value).map_err(|e| failed(&e))?;
            Ok((text, value.vtype))
        }
        Ok(_) => Err(ApiError::failed(
            "your PATH is not stored as text in the registry, so Doppel will not change it",
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((String::new(), REG_EXPAND_SZ)),
        Err(e) => Err(failed(&e)),
    }
}

fn change(edit: impl FnOnce(&str) -> Option<String>) -> ApiResult<()> {
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(KEY, KEY_READ | KEY_WRITE)
        .map_err(|e| failed(&e))?;
    let (path, kind) = read(&key)?;
    let Some(new) = edit(&path) else {
        return Ok(());
    };
    let bytes = new
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<u8>>();
    key.set_raw_value(
        VALUE,
        &winreg::RegValue {
            bytes: bytes.into(),
            vtype: kind,
        },
    )
    .map_err(|e| failed(&e))?;
    broadcast();
    Ok(())
}

/// Tells running programs (Explorer, above all) that the environment changed.
fn broadcast() {
    const TIMEOUT_MS: u32 = 2000;
    let name = w!("Environment");
    // SAFETY: the string is static and NUL-terminated; a hung window cannot block past the timeout.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(name.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            TIMEOUT_MS,
            None,
        );
    }
}

fn dir_of(target: &Path) -> String {
    target
        .parent()
        .unwrap_or(target)
        .to_string_lossy()
        .into_owned()
}

fn status_of(target: Result<&Path, &str>, path: &str) -> CliInstallStatus {
    let dir = target.map(dir_of).unwrap_or_default();
    let on_path = target.is_ok() && has(path, &dir);
    CliInstallStatus {
        available: target.is_ok(),
        unavailable_reason: target.err().map(str::to_owned),
        link_path: dir.clone(),
        bin_dir: dir,
        target: target.ok().map(|t| t.display().to_string()),
        link: if on_path {
            LinkState::Installed
        } else {
            LinkState::NotInstalled
        },
        on_path,
    }
}

/// Whether this app's folder is on the user's `PATH`.
pub fn current_status() -> ApiResult<CliInstallStatus> {
    let target = app_target();
    let path = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(KEY)
        .map_err(|e| failed(&e))
        .and_then(|key| read(&key))
        .map(|(path, _)| path)
        .unwrap_or_default();
    Ok(status_of(target.as_deref().map_err(String::as_str), &path))
}

/// Adds this app's folder to the user's `PATH`.
pub fn install_current(_replace: bool) -> ApiResult<CliInstallStatus> {
    let dir = dir_of(&app_target().map_err(ApiError::invalid)?);
    change(|path| with(path, &dir))?;
    current_status()
}

/// Takes this app's folder off the user's `PATH`.
pub fn remove_current() -> ApiResult<CliInstallStatus> {
    let dir = dir_of(&app_target().map_err(ApiError::invalid)?);
    change(|path| without(path, &dir))?;
    current_status()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIR: &str = r"C:\Apps\Doppel for Claude";

    #[test]
    fn the_folder_is_added_once_and_the_rest_stays_as_written() {
        assert_eq!(with("", DIR).as_deref(), Some(DIR));
        assert_eq!(
            with(r"%USERPROFILE%\bin;C:\x;", DIR).unwrap(),
            format!(r"%USERPROFILE%\bin;C:\x;{DIR}")
        );
        assert_eq!(with(r"C:\x", DIR).unwrap(), format!(r"C:\x;{DIR}"));
        let there = r#"C:\x;"c:\apps\doppel for claude\""#;
        assert_eq!(with(there, DIR), None);
    }

    #[test]
    fn only_the_folder_is_removed() {
        let path = format!(r"%A%\bin;;{DIR}\;C:\Apps\Doppel for Claude 2");
        assert_eq!(
            without(&path, DIR).unwrap(),
            r"%A%\bin;;C:\Apps\Doppel for Claude 2"
        );
        assert_eq!(without(r"C:\x", DIR), None);
    }

    #[test]
    fn the_status_follows_the_path() {
        let target = Path::new(DIR).join("doppel.exe");
        let status = status_of(Ok(&target), &format!(r"C:\x;{DIR}"));
        assert!(status.available && status.on_path);
        assert_eq!(status.link, LinkState::Installed);
        assert_eq!(status_of(Ok(&target), "").link, LinkState::NotInstalled);
        assert!(!status_of(Err("no"), "").available);
    }
}
