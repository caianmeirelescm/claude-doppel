//! Operating-system backends for Doppel for Claude: `macos` (bundle copy, signing), `windows` (shortcuts) and a
//! `linux` stub. Everything OS-specific lives here, so core, CLI and UI stay shared.

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod lock;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "windows")]
pub mod windows;

/// Name of the operating-system backend compiled into this build.
#[cfg(target_os = "macos")]
pub const BACKEND: &str = macos::NAME;
/// Name of the operating-system backend compiled into this build.
#[cfg(target_os = "windows")]
pub const BACKEND: &str = windows::NAME;
/// Name of the operating-system backend compiled into this build.
#[cfg(target_os = "linux")]
pub const BACKEND: &str = linux::NAME;
/// Name of the operating-system backend compiled into this build.
#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub const BACKEND: &str = "unsupported";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_name_is_set() {
        assert!(!BACKEND.is_empty());
        assert!(!doppel_core::version().is_empty());
    }
}
