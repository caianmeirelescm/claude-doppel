//! Native dialogs. Synchronous and on the main thread: the launcher has no event loop.

use crate::strings;

/// What the user chose in the update dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Rebuild the instance now.
    Update,
    /// Open as is; ask again next time (also the result of closing the dialog).
    Later,
    /// Open as is and remember not to ask again for this version.
    Skip,
}

impl Answer {
    /// Parses the value of `DOPPEL_DIALOG_ANSWER`; anything unknown means [`Answer::Later`].
    #[must_use]
    pub fn from_test_value(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "update" => Self::Update,
            "skip" => Self::Skip,
            _ => Self::Later,
        }
    }

    /// Stable name used in the dry-run output.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Update => "update",
            Self::Later => "later",
            Self::Skip => "skip",
        }
    }
}

/// Test guard: with `DOPPEL_TEST_NO_UI=1` any attempt to show a dialog panics instead of putting a real window
/// on the screen of whoever runs the tests. Every test that starts a launcher sets it.
fn forbid_ui_in_tests(what: &str) {
    if std::env::var_os("DOPPEL_TEST_NO_UI").is_some_and(|v| !v.is_empty() && v != "0") {
        panic!("DOPPEL_TEST_NO_UI is set: refusing to show a dialog ({what})");
    }
}

/// Asks whether to rebuild `name` now that Claude went from `old` to `new`.
#[must_use]
pub fn ask_update(name: &str, old: &str, new: &str) -> Answer {
    forbid_ui_in_tests("update prompt");
    imp::ask_update(&strings::update_body(name, old, new))
}

/// Shows an informational message.
pub fn info(message: &str) {
    forbid_ui_in_tests("info");
    imp::notice(message, false);
}

/// Shows an error message.
pub fn error(message: &str) {
    forbid_ui_in_tests("error");
    imp::notice(message, true);
}

#[cfg(any(target_os = "macos", windows))]
mod imp {
    use super::{Answer, strings};
    use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};

    pub fn ask_update(body: &str) -> Answer {
        let result = MessageDialog::new()
            .set_level(MessageLevel::Info)
            .set_title(strings::UPDATE_TITLE)
            .set_description(body)
            .set_buttons(MessageButtons::YesNoCancelCustom(
                strings::BUTTON_UPDATE.to_owned(),
                strings::BUTTON_LATER.to_owned(),
                strings::BUTTON_SKIP.to_owned(),
            ))
            .show();
        match result {
            MessageDialogResult::Custom(text) if text == strings::BUTTON_UPDATE => Answer::Update,
            MessageDialogResult::Custom(text) if text == strings::BUTTON_SKIP => Answer::Skip,
            _ => Answer::Later,
        }
    }

    pub fn notice(message: &str, is_error: bool) {
        MessageDialog::new()
            .set_level(if is_error {
                MessageLevel::Error
            } else {
                MessageLevel::Info
            })
            .set_title(strings::NOTICE_TITLE)
            .set_description(message)
            .set_buttons(MessageButtons::Ok)
            .show();
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod imp {
    use super::Answer;

    pub fn ask_update(_body: &str) -> Answer {
        Answer::Later
    }

    pub fn notice(message: &str, _is_error: bool) {
        eprintln!("{message}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_values_map_to_answers() {
        assert_eq!(Answer::from_test_value("update"), Answer::Update);
        assert_eq!(Answer::from_test_value(" SKIP "), Answer::Skip);
        assert_eq!(Answer::from_test_value("later"), Answer::Later);
        assert_eq!(Answer::from_test_value("nonsense"), Answer::Later);
    }
}
