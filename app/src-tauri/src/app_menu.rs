//! The menu bar of the app on macOS: Tauri's default menu, with "Check for Updates…" under "About Doppel for
//! Claude", where Mac apps usually put it. Choosing it asks the page (event `menu-check-for-updates`) to open
//! Settings and look for a newer release. Windows has no menu bar: updates are only in Settings there.

use tauri::menu::{Menu, MenuEvent, MenuItem, MenuItemKind};
use tauri::{AppHandle, Emitter, Runtime};

use crate::events::MENU_CHECK_FOR_UPDATES;

/// Id of the "Check for Updates…" item.
pub const CHECK_FOR_UPDATES_ID: &str = "check-for-updates";
/// Its label, as Mac apps write it.
pub const CHECK_FOR_UPDATES_LABEL: &str = "Check for Updates\u{2026}";

/// Tauri's default menu with "Check for Updates…" right after "About".
pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let menu = Menu::default(app)?;
    let items = menu.items()?;
    // On macOS the first submenu is the app menu, and "About" is its first item.
    if let Some(app_menu) = items.first().and_then(MenuItemKind::as_submenu) {
        let item = MenuItem::with_id(
            app,
            CHECK_FOR_UPDATES_ID,
            CHECK_FOR_UPDATES_LABEL,
            true,
            None::<&str>,
        )?;
        app_menu.insert(&item, 1)?;
    }
    Ok(menu)
}

/// Handles the items of [`build`]; the default items handle themselves.
pub fn on_event<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    if event.id() == CHECK_FOR_UPDATES_ID {
        // The page may not be listening yet; it checks when it opens anyway.
        let _ = app.emit(MENU_CHECK_FOR_UPDATES, ());
    }
}
