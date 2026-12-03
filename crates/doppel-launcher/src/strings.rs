//! Every user-facing string of the launcher, in one place so it can be localized later.
//!
//! The update-dialog strings are only used on macOS.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

/// Title of the "Claude was updated" dialog.
pub const UPDATE_TITLE: &str = "Claude was updated";
/// Button: rebuild the instance now.
pub const BUTTON_UPDATE: &str = "Update";
/// Button: open the instance as it is and ask again next time.
pub const BUTTON_LATER: &str = "Not now";
/// Button: open the instance and do not ask again for this version.
pub const BUTTON_SKIP: &str = "Skip this version";

/// Title of the informational and error dialogs.
pub const NOTICE_TITLE: &str = "Doppel for Claude";
/// Shown when no `doppel` command-line tool can be found to run the rebuild.
pub const CLI_MISSING: &str = "Open Doppel for Claude to update this instance.";
/// Shown when the instance is neither in the store nor annotated in its own Info.plist.
pub const NOT_REGISTERED: &str =
    "This Doppel instance is not registered. Open Doppel for Claude to repair it.";
/// Shown when the original Electron binary is missing from the bundle.
pub const BINARY_MISSING: &str =
    "This Doppel instance is damaged. Open Doppel for Claude to repair it.";

/// Shown when the launcher was started without the instance to open.
#[cfg(windows)]
pub const NO_INSTANCE: &str =
    "Open a Claude instance from the Start menu, or from Doppel for Claude.";

/// Body of the update dialog.
#[must_use]
pub fn update_body(name: &str, old: &str, new: &str) -> String {
    format!(
        "Claude was updated from {old} to {new}. Update \u{201c}{name}\u{201d} now? \
         It takes about a minute and keeps your login."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_names_versions_and_instance() {
        assert_eq!(
            update_body("Work", "7.1.0", "7.2.0"),
            "Claude was updated from 7.1.0 to 7.2.0. Update \u{201c}Work\u{201d} now? \
             It takes about a minute and keeps your login."
        );
    }
}
