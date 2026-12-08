//! Tauri backend of Doppel for Claude.
//!
//! The windows talk to the Rust side through the commands of [`commands`] and the events of [`events`]; the
//! logic lives in [`service`], which calls the same operations as the `doppel` command line
//! (`doppel_cli::ops`).
//!
//! * [`error`]: [`ApiError`](error::ApiError), `{ code, message }`;
//! * [`types`]: what commands take and return;
//! * [`events`]: `build-progress`, `build-finished`, `build-failed`, `base-app-changed`;
//! * [`state`]: the build lock, the context factory and the icon cache;
//! * [`watcher`]: notices Claude Desktop being installed or removed;
//! * [`window`]: the window material (macOS vibrancy behind the sidebar) and the command that reports it;
//! * [`cli_install`]: the "install the `doppel` command in the terminal" symlink;
//! * [`updater`]: updates of Doppel for Claude itself, from the GitHub releases;
//! * [`app_menu`]: the macOS menu bar, with "Check for Updates…".

#[cfg(target_os = "macos")]
pub mod app_menu;
pub mod cli_install;
pub mod commands;
pub mod error;
pub mod events;
pub mod service;
pub mod state;
pub mod types;
pub mod updater;
#[cfg(windows)]
mod user_path;
pub mod watcher;
pub mod window;

#[cfg(test)]
mod testing;

use tauri::Manager;

use crate::commands::TauriSink;
use crate::state::AppState;
use crate::watcher::WatchHandle;

/// Keeps the folder watch alive for as long as the app runs.
struct Watch(#[allow(dead_code)] Option<WatchHandle>);

/// Builds and runs the Tauri application.
///
/// # Panics
///
/// Panics if the Tauri runtime fails to start.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder
        .menu(app_menu::build)
        .on_menu_event(app_menu::on_event);
    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::for_system())
        .setup(|app| {
            let state = app.state::<AppState>().inner().clone();
            // Not being able to watch only costs the automatic "Claude appeared" hint: the welcome screen
            // still has its "check again" button.
            let handle = watcher::start(&state, TauriSink(app.handle().clone())).ok();
            app.manage(Watch(handle));
            // The page paints its sidebar transparent only when this succeeds (see `window::window_vibrancy`).
            app.manage(window::apply(app));
            // What earlier updates left behind (downloads, sidecars that open instances used).
            std::thread::spawn(updater::clean_leftovers);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_status,
            commands::list_instances,
            commands::open_official_app,
            commands::quit_official_app,
            commands::official_icon,
            commands::create_instance,
            commands::edit_instance,
            commands::adopt_instance,
            commands::rebuild_instance,
            commands::rebuild_outdated,
            commands::delete_instance,
            commands::list_kept_profiles,
            commands::restore_kept_profile,
            commands::forget_kept_profile,
            commands::open_instance,
            commands::quit_instance,
            commands::login_plan,
            commands::login_execute,
            commands::login_paste,
            commands::doctor,
            commands::get_settings,
            commands::set_setting,
            commands::list_presets,
            commands::preview_icon,
            commands::pick_base_app,
            commands::open_download_page,
            commands::signing_identities,
            commands::signing_status,
            commands::setup_local_signing,
            commands::cli_install_status,
            commands::install_cli,
            commands::uninstall_cli,
            commands::check_for_update,
            commands::install_update,
            window::window_vibrancy,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Doppel for Claude");
}
