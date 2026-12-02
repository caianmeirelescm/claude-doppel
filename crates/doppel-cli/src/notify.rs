//! macOS notifications through `osascript`.

use std::process::{Command, Stdio};

/// The AppleScript that shows a notification. The text arrives as arguments (`argv`), never inside the script,
/// so no quoting rule can break it.
pub const SCRIPT: [&str; 3] = [
    "on run argv",
    "display notification (item 1 of argv) with title (item 2 of argv)",
    "end run",
];

/// Shortens `text` to at most `max` characters, adding an ellipsis when it was cut.
#[must_use]
pub fn shorten(text: &str, max: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let mut out: String = flat.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Whether notifications are switched off for tests: always in this crate's own unit tests, and in any process
/// that has `DOPPEL_TEST_NO_UI` set to something other than "" or "0" (the same convention as the launcher's dialog
/// guard; the integration tests set it on the processes they start, and CI sets it for the whole job). Tests of a
/// crate that uses this one as a dependency use `Context::quiet` instead. Nothing sets it for `cargo run`, so a
/// development run shows real notifications.
fn suppressed() -> bool {
    cfg!(test) || ui_disabled(std::env::var_os("DOPPEL_TEST_NO_UI").as_deref())
}

fn ui_disabled(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_some_and(|v| !v.is_empty() && v != "0")
}

/// Shows a notification. Does nothing (and reports nothing) outside macOS, under the test guard (see
/// [`suppressed`]) or if `osascript` fails.
pub fn post(title: &str, message: &str) {
    if !cfg!(target_os = "macos") || suppressed() {
        return;
    }
    let mut command = Command::new("/usr/bin/osascript");
    for line in SCRIPT {
        command.args(["-e", line]);
    }
    let _ = command
        .arg(shorten(message, 240))
        .arg(shorten(title, 80))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_is_shortened_with_an_ellipsis() {
        assert_eq!(shorten("short", 10), "short");
        assert_eq!(shorten("abcdefghij", 5), "abcd…");
        assert_eq!(shorten("a\n  b\tc", 10), "a b c");
    }

    #[test]
    fn the_test_guard_follows_the_env_convention() {
        use std::ffi::OsStr;
        assert!(!ui_disabled(None));
        assert!(!ui_disabled(Some(OsStr::new(""))));
        assert!(!ui_disabled(Some(OsStr::new("0"))));
        assert!(ui_disabled(Some(OsStr::new("1"))));
        assert!(ui_disabled(Some(OsStr::new("yes"))));
    }

    #[test]
    fn posting_is_a_no_op_in_tests() {
        // `cfg!(test)` makes this crate's own tests quiet; if it did not, this would put a notification on screen.
        assert!(suppressed());
        post("Doppel for Claude", "This must never be shown.");
    }

    #[test]
    fn the_script_takes_its_text_from_arguments() {
        assert!(SCRIPT.iter().any(|line| line.contains("item 1 of argv")));
        assert!(SCRIPT.iter().all(|line| !line.contains('"')));
    }
}
