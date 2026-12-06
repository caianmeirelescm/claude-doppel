//! Tiny launcher that opens a Doppel instance: on macOS it is the main executable of a copied app (`unix.rs`), on
//! Windows the target of a shortcut (`windows.rs`).
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(unix)]
mod bundle;
#[cfg(unix)]
mod cli;
#[cfg(unix)]
mod dialog;
#[cfg(unix)]
mod running;
mod strings;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use std::ffi::OsString;
use std::process::ExitCode;

#[cfg(unix)]
use unix as imp;
#[cfg(windows)]
use windows as imp;

/// Flag that prints the launcher version. Deliberately not `--version`: every other argument is forwarded to
/// Electron, which has its own `--version`.
const VERSION_FLAG: &str = "--doppel-launcher-version";

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|arg| arg == VERSION_FLAG) {
        println!("doppel-launcher {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    imp::run(args)
}
