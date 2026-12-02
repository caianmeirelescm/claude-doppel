//! Tauri backend of Doppel for Claude. Commands that call into `doppel-core` and `doppel-platform` land in a
//! later milestone.

/// Builds and runs the Tauri application.
///
/// # Panics
///
/// Panics if the Tauri runtime fails to start.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running Doppel for Claude");
}
