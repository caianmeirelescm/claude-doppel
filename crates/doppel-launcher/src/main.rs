//! Tiny launcher that becomes the main executable of each Doppel instance. Kept dependency-free so it starts
//! fast; the real behavior lands in a later milestone.

use std::env;

/// Text printed for `--version`.
fn version_line() -> String {
    format!("doppel-launcher {}", env!("CARGO_PKG_VERSION"))
}

fn main() {
    if env::args()
        .skip(1)
        .any(|arg| arg == "--version" || arg == "-V")
    {
        println!("{}", version_line());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_line_starts_with_binary_name() {
        assert!(version_line().starts_with("doppel-launcher "));
    }
}
