//! The shortcut (`.lnk`) of an instance: written with its own AppUserModelID, and read back to prove whose it is.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::thread;

use doppel_core::{Error, Instance, Result};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW};
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantToStringAlloc};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READ,
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{IShellLinkW, SHStrDupW, SLGP_RAWPATH, ShellLink};
use windows::core::{HSTRING, Interface};

/// Argument that says which instance the launcher opens.
pub const INSTANCE_FLAG: &str = "--instance";
/// File name of the launcher.
pub const LAUNCHER_EXE: &str = "doppel-launcher.exe";
/// Extension of a shortcut.
pub(super) const EXTENSION: &str = "lnk";

/// What a shortcut holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Link {
    pub target: PathBuf,
    pub arguments: String,
    pub icon: PathBuf,
    pub app_id: String,
    pub description: String,
}

/// The AppUserModelID of an instance: it gives its windows their own taskbar button.
#[must_use]
pub fn app_user_model_id(instance: &Instance) -> String {
    format!("Doppel.Instance.{}", instance.id.simple())
}

impl Link {
    pub(super) fn of(instance: &Instance, launcher: &Path, icon: &Path) -> Self {
        Self {
            target: launcher.to_path_buf(),
            arguments: format!("{INSTANCE_FLAG} {}", instance.id),
            icon: icon.to_path_buf(),
            app_id: app_user_model_id(instance),
            description: format!("Claude — {}", instance.name),
        }
    }

    /// Whether it opens `instance` with a Doppel launcher.
    pub(super) fn belongs_to(&self, instance: &Instance) -> bool {
        self.target
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(LAUNCHER_EXE))
            && self.arguments.trim() == format!("{INSTANCE_FLAG} {}", instance.id)
    }
}

/// Runs `work` on a thread of its own with COM initialized, whatever the caller's thread does with COM.
pub(super) fn with_com<T: Send>(
    work: impl FnOnce() -> windows::core::Result<T> + Send,
) -> windows::core::Result<T> {
    thread::scope(|scope| {
        scope
            .spawn(|| {
                // SAFETY: a fresh thread; balanced by the CoUninitialize below.
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
                let result = work();
                // SAFETY: balances the call above; every COM object of `work` was dropped with it.
                unsafe { CoUninitialize() };
                result
            })
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

fn create() -> windows::core::Result<IShellLinkW> {
    // SAFETY: plain COM activation on a thread with COM initialized.
    unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }
}

/// A string as the shell's properties want it (`VT_LPWSTR`; `PROPVARIANT::from` makes a `VT_BSTR`).
pub(super) fn text_value(text: &str) -> windows::core::Result<PROPVARIANT> {
    let mut value = PROPVARIANT::default();
    // SAFETY: the type and the member that goes with it are set together; the value frees the string when dropped.
    unsafe {
        let text = SHStrDupW(&HSTRING::from(text))?;
        let inner = &mut *value.Anonymous.Anonymous;
        inner.vt = VT_LPWSTR;
        inner.Anonymous.pwszVal = text;
    }
    Ok(value)
}

fn failed(what: &str, path: &Path, e: &windows::core::Error) -> Error {
    Error::Platform(format!(
        "cannot {what} the shortcut {}: {e}",
        path.display()
    ))
}

/// Writes `link` to `path`, replacing what is there.
pub(super) fn write(path: &Path, link: &Link) -> Result<()> {
    with_com(|| {
        let shell = create()?;
        // SAFETY: every string outlives its call; the interfaces are those of a live shell link.
        unsafe {
            shell.SetPath(&HSTRING::from(link.target.as_path()))?;
            shell.SetArguments(&HSTRING::from(&link.arguments))?;
            shell.SetIconLocation(&HSTRING::from(link.icon.as_path()), 0)?;
            shell.SetDescription(&HSTRING::from(&link.description))?;
            if let Some(folder) = link.target.parent() {
                shell.SetWorkingDirectory(&HSTRING::from(folder))?;
            }
            let store: IPropertyStore = shell.cast()?;
            store.SetValue(&PKEY_AppUserModel_ID, &text_value(&link.app_id)?)?;
            store.Commit()?;
            let file: IPersistFile = shell.cast()?;
            file.Save(&HSTRING::from(path), true)
        }
    })
    .map_err(|e| failed("write", path, &e))
}

/// Moves `from` to `to`, where nothing may be.
pub(super) fn place_new(from: &Path, to: &Path) -> Result<()> {
    // SAFETY: both strings outlive the call.
    unsafe {
        MoveFileExW(
            &HSTRING::from(from),
            &HSTRING::from(to),
            MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|e| failed("place", to, &e))
}

/// Reads the shortcut at `path` without resolving (or changing) it.
pub(super) fn read(path: &Path) -> Result<Link> {
    const LONGEST: usize = 32 * 1024;
    with_com(|| {
        let shell = create()?;
        let mut buffer = vec![0u16; LONGEST];
        let text = |buffer: &[u16]| {
            let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
            OsString::from_wide(&buffer[..end])
        };
        // SAFETY: the buffers are owned and their lengths are passed along; the interfaces are live.
        unsafe {
            let file: IPersistFile = shell.cast()?;
            file.Load(&HSTRING::from(path), STGM_READ)?;
            shell.GetPath(&mut buffer, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)?;
            let target = PathBuf::from(text(&buffer));
            shell.GetArguments(&mut buffer)?;
            let arguments = text(&buffer).to_string_lossy().into_owned();
            let mut index = 0;
            shell.GetIconLocation(&mut buffer, &raw mut index)?;
            let icon = PathBuf::from(text(&buffer));
            shell.GetDescription(&mut buffer)?;
            let description = text(&buffer).to_string_lossy().into_owned();
            let store: IPropertyStore = shell.cast()?;
            let value = store.GetValue(&PKEY_AppUserModel_ID)?;
            let app_id = match PropVariantToStringAlloc(&raw const value) {
                Ok(raw) => {
                    let id = raw.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(raw.as_ptr().cast()));
                    id
                }
                Err(_) => String::new(),
            };
            Ok(Link {
                target,
                arguments,
                icon,
                app_id,
                description,
            })
        }
    })
    .map_err(|e| failed("read", path, &e))
}

/// Tells the shell that `path` changed, so the Start menu and the icon follow.
pub(super) fn notify_shell(path: &Path) {
    use windows::Win32::UI::Shell::{SHCNE_UPDATEITEM, SHCNF_PATHW, SHChangeNotify};
    let wide = HSTRING::from(path);
    // SAFETY: the string is NUL-terminated and outlives the call, which copies it.
    unsafe {
        SHChangeNotify(
            SHCNE_UPDATEITEM,
            SHCNF_PATHW,
            Some(wide.as_ptr().cast()),
            None,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_round_trips() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("Wörk & “co”.lnk");
        let link = Link {
            target: tmp.path().join(LAUNCHER_EXE),
            arguments: "--instance abc".to_owned(),
            icon: tmp.path().join("i.ico"),
            app_id: "Doppel.Instance.abc".to_owned(),
            description: "Claude — Wörk".to_owned(),
        };
        write(&path, &link).unwrap();
        assert_eq!(read(&path).unwrap(), link);
        let arguments = "x".to_owned();
        write(&path, &Link { arguments, ..link }).unwrap();
        assert_eq!(read(&path).unwrap().arguments, "x");
    }

    #[test]
    fn garbage_is_not_a_shortcut() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("x.lnk");
        std::fs::write(&path, "no").unwrap();
        assert!(read(&path).is_err());
        let other = tmp.path().join("y.lnk");
        std::fs::write(&other, "other").unwrap();
        assert!(place_new(&other, &path).is_err(), "taken");
        assert_eq!(std::fs::read(&path).unwrap(), b"no");
        assert!(read(&tmp.path().join("none.lnk")).is_err());
    }
}
