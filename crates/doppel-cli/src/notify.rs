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

/// Shows a notification. Does nothing (and reports nothing) outside macOS or if `osascript` fails.
pub fn post(title: &str, message: &str) {
    if !cfg!(target_os = "macos") {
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
    fn the_script_takes_its_text_from_arguments() {
        assert!(SCRIPT.iter().any(|line| line.contains("item 1 of argv")));
        assert!(SCRIPT.iter().all(|line| !line.contains('"')));
    }
}
