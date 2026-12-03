//! The taskbar button of an instance.
//!
//! Claude sets one AppUserModelID for its whole process, so every instance would share the button of the official app.
//! The ID on a window wins over that of its process: the resident launcher sets it on each window of the instance,
//! together with what a button pinned from that window starts.

use std::collections::HashMap;
use std::path::Path;

use doppel_core::Instance;
use windows::Win32::Foundation::{HWND, LPARAM, PROPERTYKEY};
use windows::Win32::Storage::EnhancedStorage::{
    PKEY_AppUserModel_ID, PKEY_AppUserModel_RelaunchCommand,
    PKEY_AppUserModel_RelaunchDisplayNameResource, PKEY_AppUserModel_RelaunchIconResource,
};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetWindow, GetWindowThreadProcessId,
};
use windows::core::BOOL;

use super::shortcut::{INSTANCE_FLAG, app_user_model_id, text_value, with_com};

/// How often a window that refuses its properties is tried again.
const MAX_TRIES: u8 = 5;

/// What the windows of an instance carry.
#[derive(Debug, Clone)]
pub(super) struct Brand {
    values: Vec<(PROPERTYKEY, String)>,
}

impl Brand {
    /// `icon` is the icon file of the instance, when it is known.
    pub(super) fn of(instance: &Instance, launcher: &Path, icon: Option<&Path>) -> Self {
        let mut values = vec![
            (
                PKEY_AppUserModel_RelaunchCommand,
                format!("\"{}\" {INSTANCE_FLAG} {}", launcher.display(), instance.id),
            ),
            (
                PKEY_AppUserModel_RelaunchDisplayNameResource,
                instance.name.clone(),
            ),
        ];
        if let Some(icon) = icon {
            let resource = format!("{},0", icon.display());
            values.push((PKEY_AppUserModel_RelaunchIconResource, resource));
        }
        // The ID last: the taskbar reads the others when it changes.
        values.push((PKEY_AppUserModel_ID, app_user_model_id(instance)));
        Self { values }
    }

    fn put_on(&self, window: isize) -> windows::core::Result<()> {
        with_com(|| {
            // SAFETY: a stale window handle makes the call fail; the values outlive their calls.
            unsafe {
                let store: IPropertyStore = SHGetPropertyStoreForWindow(hwnd(window))?;
                for (key, value) in &self.values {
                    store.SetValue(key, &text_value(value)?)?;
                }
                store.Commit()
            }
        })
    }
}

fn hwnd(window: isize) -> HWND {
    HWND(window as *mut _)
}

/// The top-level windows of a process that no other window owns, shown or not.
fn windows_of(pid: u32) -> Vec<isize> {
    struct Search {
        pid: u32,
        found: Vec<isize>,
    }
    unsafe extern "system" fn visit(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: the pointer is the `Search` below, which outlives the enumeration.
        let search = unsafe { &mut *(search.0 as *mut Search) };
        let mut pid = 0u32;
        // SAFETY: `pid` is a valid output; a stale window only makes the calls fail.
        let owned = unsafe {
            GetWindowThreadProcessId(window, Some(&raw mut pid));
            GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.is_invalid())
        };
        if pid == search.pid && !owned {
            search.found.push(window.0 as isize);
        }
        true.into()
    }
    let mut search = Search {
        pid,
        found: Vec::new(),
    };
    // SAFETY: the callback only runs during the call, which `search` outlives.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&raw mut search as isize)) };
    search.found
}

/// The windows seen so far, with how often each was tried; `MAX_TRIES` is done.
#[derive(Debug, Default)]
pub(super) struct Branded(HashMap<isize, u8>);

impl Branded {
    /// Brands the windows of `pid` that were not branded yet.
    pub(super) fn update(&mut self, pid: u32, brand: &Brand) {
        let windows = windows_of(pid);
        self.0.retain(|window, _| windows.contains(window));
        for window in windows {
            let tries = self.0.entry(window).or_insert(0);
            if *tries < MAX_TRIES {
                *tries = if brand.put_on(window).is_ok() {
                    MAX_TRIES
                } else {
                    *tries + 1
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use doppel_core::{IconSpec, NewInstance, Placement, Store};
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW,
    };
    use windows::core::w;

    fn value(window: isize, key: PROPERTYKEY) -> String {
        with_com(|| {
            // SAFETY: the window is alive; the string is freed after it was copied.
            unsafe {
                let store: IPropertyStore = SHGetPropertyStoreForWindow(hwnd(window))?;
                let value = store.GetValue(&raw const key)?;
                let raw = PropVariantToStringAlloc(&raw const value)?;
                let text = raw.to_string().unwrap_or_default();
                CoTaskMemFree(Some(raw.as_ptr().cast()));
                Ok(text)
            }
        })
        .unwrap()
    }

    #[test]
    fn a_window_gets_the_identity_of_its_instance() {
        let tmp = tempfile::tempdir().unwrap();
        let instance = Store::in_dir(tmp.path().join("store"))
            .add(NewInstance {
                name: "Work".to_owned(),
                icon: IconSpec::default(),
                update_check: None,
                claude_config_dir: None,
                placement: Placement::Derived {
                    app_path: tmp.path().join("Work.lnk"),
                    data: doppel_core::DataLayout::new(tmp.path()),
                },
            })
            .unwrap();
        let brand = Brand::of(
            &instance,
            Path::new(r"C:\a b\l.exe"),
            Some(Path::new("i.ico")),
        );
        // Never shown.
        // SAFETY: a plain window of a system class, destroyed below on the same thread.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("test"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        let handle = window.0 as isize;
        assert!(windows_of(std::process::id()).contains(&handle));

        let mut branded = Branded::default();
        branded.update(std::process::id(), &brand);
        assert_eq!(branded.0.get(&handle), Some(&MAX_TRIES));
        assert_eq!(
            value(handle, PKEY_AppUserModel_ID),
            app_user_model_id(&instance)
        );
        assert_eq!(
            value(handle, PKEY_AppUserModel_RelaunchCommand),
            format!(r#""C:\a b\l.exe" --instance {}"#, instance.id)
        );
        assert_eq!(
            value(handle, PKEY_AppUserModel_RelaunchIconResource),
            "i.ico,0"
        );

        // SAFETY: created above on this thread.
        unsafe { DestroyWindow(window) }.unwrap();
        branded.update(std::process::id(), &brand);
        assert!(!branded.0.contains_key(&handle));
    }
}
