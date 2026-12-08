//! The Tauri commands: thin wrappers that open a context on a worker thread and call [`crate::service`].
//!
//! Every command is `async`, runs its blocking work with `spawn_blocking` and returns `Result<T, ApiError>`.
//! The operations that build or delete apps first take the build lock and fail with `busy` when another one is
//! running.

use std::path::PathBuf;
use std::time::Duration;

use doppel_core::IconSpec;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_opener::OpenerExt;

#[cfg(not(windows))]
use crate::cli_install as command_install;
use crate::cli_install::CliInstallStatus;
use crate::error::{ApiError, ApiResult, ErrorCode};
use crate::events::{Event, EventSink};
use crate::service;
use crate::state::AppState;
use crate::types::{
    AppStatus, BaseInfo, BuildResult, CreateInstanceRequest, DeleteResult, DoctorReport,
    EditInstanceRequest, InstanceList, KeptProfileView, LoginPlan, LoginResult, PresetInfo,
    RebuildSummary, SettingsView, SetupSigningResult, SigningIdentity, SigningStatus,
};
use crate::updater::{self, Curl, UpdateCheck};
#[cfg(windows)]
use crate::user_path as command_install;

/// Sends events to the windows.
pub struct TauriSink(pub AppHandle);

impl EventSink for TauriSink {
    fn emit(&self, event: Event) {
        let _ = self.0.emit(event.name(), event.payload());
    }
}

/// Runs `work` on a blocking thread.
async fn blocking<T, F>(work: F) -> ApiResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> ApiResult<T> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| ApiError::failed(format!("the operation stopped unexpectedly: {e}")))?
}

/// Runs `work` with a context, on a blocking thread.
async fn with_context<T, F>(state: &AppState, work: F) -> ApiResult<T>
where
    T: Send + 'static,
    F: FnOnce(&doppel_cli::Context) -> ApiResult<T> + Send + 'static,
{
    let state = state.clone();
    blocking(move || work(&state.context()?)).await
}

/// Like [`with_context`], but holds the build lock for the whole operation.
async fn with_build_lock<T, F>(state: &AppState, work: F) -> ApiResult<T>
where
    T: Send + 'static,
    F: FnOnce(&doppel_cli::Context) -> ApiResult<T> + Send + 'static,
{
    let guard = state.try_busy()?;
    let state = state.clone();
    blocking(move || {
        let _guard = guard;
        work(&state.context()?)
    })
    .await
}

/// Whether Claude Desktop is found, how many instances exist and whether signing is ready.
#[tauri::command]
pub async fn get_status(state: State<'_, AppState>) -> ApiResult<AppStatus> {
    let state = state.inner().clone();
    blocking(move || match state.context() {
        Ok(ctx) => service::status(&ctx),
        Err(error) if error.code == ErrorCode::Unsupported => Ok(service::unsupported_status()),
        Err(error) => Err(error),
    })
    .await
}

/// The instances with status and running state.
#[tauri::command]
pub async fn list_instances(state: State<'_, AppState>) -> ApiResult<InstanceList> {
    with_context(state.inner(), service::list_instances).await
}

/// Opens the official Claude app on its own profile, or brings it to the front. Nothing about it is changed.
#[tauri::command]
pub async fn open_official_app(state: State<'_, AppState>) -> ApiResult<()> {
    with_context(state.inner(), service::open_official).await
}

/// Asks the official Claude app to quit, as its own Quit would.
#[tauri::command]
pub async fn quit_official_app(state: State<'_, AppState>) -> ApiResult<()> {
    with_context(state.inner(), service::quit_official).await
}

/// The icon of the official Claude app as it is: a PNG, base64 without the `data:` prefix.
#[tauri::command]
pub async fn official_icon(state: State<'_, AppState>) -> ApiResult<String> {
    let inner = state.inner().clone();
    with_context(state.inner(), move |ctx| {
        service::official_icon(ctx, inner.base_icons())
    })
    .await
}

/// Creates and builds an instance (events: `build-progress`, `build-finished` / `build-failed`).
#[tauri::command]
pub async fn create_instance(
    app: AppHandle,
    state: State<'_, AppState>,
    req: CreateInstanceRequest,
) -> ApiResult<BuildResult> {
    with_build_lock(state.inner(), move |ctx| {
        service::create_instance(ctx, &TauriSink(app), req)
    })
    .await
}

/// Edits an instance; rebuilds when the name or the icon changed (same events as `create_instance`).
#[tauri::command]
pub async fn edit_instance(
    app: AppHandle,
    state: State<'_, AppState>,
    key: String,
    req: EditInstanceRequest,
) -> ApiResult<BuildResult> {
    with_build_lock(state.inner(), move |ctx| {
        service::edit_instance(ctx, &TauriSink(app), &key, req)
    })
    .await
}

/// Adopts a hand-made copy of Claude and rebuilds it with the launcher (same events as `create_instance`).
#[tauri::command]
pub async fn adopt_instance(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> ApiResult<BuildResult> {
    with_build_lock(state.inner(), move |ctx| {
        service::adopt_instance(ctx, &TauriSink(app), &PathBuf::from(path))
    })
    .await
}

/// Rebuilds an instance from the installed Claude app; `launch` opens it afterwards.
#[tauri::command]
pub async fn rebuild_instance(
    app: AppHandle,
    state: State<'_, AppState>,
    key: String,
    launch: bool,
) -> ApiResult<BuildResult> {
    with_build_lock(state.inner(), move |ctx| {
        service::rebuild_instance(ctx, &TauriSink(app), &key, launch)
    })
    .await
}

/// Rebuilds every instance built from an older Claude, one by one.
#[tauri::command]
pub async fn rebuild_outdated(
    app: AppHandle,
    state: State<'_, AppState>,
) -> ApiResult<RebuildSummary> {
    with_build_lock(state.inner(), move |ctx| {
        service::rebuild_outdated(ctx, &TauriSink(app))
    })
    .await
}

/// Deletes an instance (app and, unless `keep_data`, data go to the Trash). With `keep_data` the instance is
/// remembered, so `restore_kept_profile` can bring it back.
#[tauri::command]
pub async fn delete_instance(
    state: State<'_, AppState>,
    key: String,
    keep_data: bool,
) -> ApiResult<DeleteResult> {
    with_build_lock(state.inner(), move |ctx| {
        service::delete_instance(ctx, &key, keep_data)
    })
    .await
}

/// The deleted instances whose login and data were kept (what "Restore a deleted instance" lists).
#[tauri::command]
pub async fn list_kept_profiles(state: State<'_, AppState>) -> ApiResult<Vec<KeptProfileView>> {
    with_context(state.inner(), service::list_kept_profiles).await
}

/// Brings a kept profile back as an instance with the same bundle id and data folder, and builds it (same events
/// as `create_instance`, keyed by `key`).
#[tauri::command]
pub async fn restore_kept_profile(
    app: AppHandle,
    state: State<'_, AppState>,
    key: String,
    name: Option<String>,
) -> ApiResult<BuildResult> {
    with_build_lock(state.inner(), move |ctx| {
        service::restore_kept_profile(ctx, &TauriSink(app), &key, name.as_deref())
    })
    .await
}

/// Drops a kept profile. The data folder is not touched.
#[tauri::command]
pub async fn forget_kept_profile(state: State<'_, AppState>, key: String) -> ApiResult<()> {
    with_build_lock(state.inner(), move |ctx| {
        service::forget_kept_profile(ctx, &key)
    })
    .await
}

/// Opens an instance.
#[tauri::command]
pub async fn open_instance(state: State<'_, AppState>, key: String) -> ApiResult<()> {
    with_context(state.inner(), move |ctx| service::open_instance(ctx, &key)).await
}

/// Asks an instance to quit.
#[tauri::command]
pub async fn quit_instance(state: State<'_, AppState>, key: String) -> ApiResult<()> {
    with_context(state.inner(), move |ctx| service::quit_instance(ctx, &key)).await
}

/// The running apps a login would quit. Show it and ask before calling `login_execute`.
#[tauri::command]
pub async fn login_plan(state: State<'_, AppState>, key: String) -> ApiResult<LoginPlan> {
    with_context(state.inner(), move |ctx| service::login_plan(ctx, &key)).await
}

/// Quits the apps of the plan and opens the instance. `confirmed` are the labels the user saw in the plan.
#[tauri::command]
pub async fn login_execute(
    state: State<'_, AppState>,
    key: String,
    confirmed: Option<Vec<String>>,
) -> ApiResult<LoginResult> {
    with_context(state.inner(), move |ctx| {
        service::login_execute(ctx, &key, confirmed.as_deref())
    })
    .await
}

/// Hands a pasted sign-in link to an instance.
#[tauri::command]
pub async fn login_paste(state: State<'_, AppState>, key: String, link: String) -> ApiResult<()> {
    with_context(state.inner(), move |ctx| {
        service::login_paste(ctx, &key, &link)
    })
    .await
}

/// Checks every instance and the environment.
#[tauri::command]
pub async fn doctor(state: State<'_, AppState>) -> ApiResult<DoctorReport> {
    with_context(state.inner(), service::run_doctor).await
}

/// The settings.
#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> ApiResult<SettingsView> {
    with_context(state.inner(), service::get_settings).await
}

/// Changes one setting and returns the settings afterwards.
#[tauri::command]
pub async fn set_setting(
    state: State<'_, AppState>,
    key: String,
    value: String,
) -> ApiResult<SettingsView> {
    with_context(state.inner(), move |ctx| {
        service::set_setting(ctx, &key, &value)
    })
    .await
}

/// The color presets of the icon editor.
#[tauri::command]
pub async fn list_presets() -> ApiResult<Vec<PresetInfo>> {
    Ok(service::list_presets())
}

/// Renders the icon as a 256 px PNG, base64-encoded.
#[tauri::command]
pub async fn preview_icon(state: State<'_, AppState>, spec: IconSpec) -> ApiResult<String> {
    let inner = state.inner().clone();
    with_context(state.inner(), move |ctx| {
        service::preview_icon(ctx, inner.base_icons(), &spec)
    })
    .await
}

/// Validates an app picked as "Claude is installed elsewhere" and saves it in the settings.
#[tauri::command]
pub async fn pick_base_app(state: State<'_, AppState>, path: String) -> ApiResult<BaseInfo> {
    with_context(state.inner(), move |ctx| {
        service::pick_base_app(ctx, &PathBuf::from(path))
    })
    .await
}

/// Opens the download page of Claude Desktop in the default browser.
#[tauri::command]
pub async fn open_download_page(app: AppHandle) -> ApiResult<()> {
    app.opener()
        .open_url(service::DOWNLOAD_URL, None::<&str>)
        .map_err(|e| ApiError::failed(format!("cannot open the browser: {e}")))
}

/// The code-signing identities of the keychain.
#[tauri::command]
pub async fn signing_identities(state: State<'_, AppState>) -> ApiResult<Vec<SigningIdentity>> {
    with_context(state.inner(), service::signing_identities).await
}

/// The state of the signing certificate and whether builds can sign (read-only).
#[tauri::command]
pub async fn signing_status(state: State<'_, AppState>) -> ApiResult<SigningStatus> {
    with_context(state.inner(), service::signing_state).await
}

/// Creates the "Doppel Local Signing" certificate in the login keychain and trusts it for code signing, or adds
/// the trust again when only that is missing. Only the "Set up signing" button calls it. macOS asks for the
/// password. `renew` replaces an expiring certificate (privacy permissions then have to be granted again).
#[tauri::command]
pub async fn setup_local_signing(
    state: State<'_, AppState>,
    renew: Option<bool>,
) -> ApiResult<SetupSigningResult> {
    with_build_lock(state.inner(), move |ctx| {
        service::setup_local_signing(ctx, renew.unwrap_or(false))
    })
    .await
}

/// Where the `doppel` command stands: whether this app can install it, what `~/.local/bin/doppel` is now and
/// whether `~/.local/bin` is on the `PATH` of a new terminal.
#[tauri::command]
pub async fn cli_install_status() -> ApiResult<CliInstallStatus> {
    blocking(command_install::current_status).await
}

/// Links `~/.local/bin/doppel` to the `doppel` inside this app. A regular file is never overwritten; a link to
/// somewhere else is only replaced with `replace`. Only the "Install command" button calls it.
#[tauri::command]
pub async fn install_cli(replace: Option<bool>) -> ApiResult<CliInstallStatus> {
    blocking(move || command_install::install_current(replace.unwrap_or(false))).await
}

/// Removes `~/.local/bin/doppel` when it is a link to this app (or a dangling one).
#[tauri::command]
pub async fn uninstall_cli() -> ApiResult<CliInstallStatus> {
    blocking(command_install::remove_current).await
}

/// Looks for a newer release of Doppel for Claude on GitHub (downloads only the `SHA256SUMS.txt` of the latest
/// release). Called when the app opens, if the `check-app-updates` setting is on, and by "Check for updates".
#[tauri::command]
pub async fn check_for_update(state: State<'_, AppState>) -> ApiResult<UpdateCheck> {
    let state = state.inner().clone();
    blocking(move || service::check_for_update(&state, &Curl, updater::current_location())).await
}

/// Downloads, checks and installs the update the last check found (events: `update-progress`), then quits: the new
/// version opens on its own. Only the "Update" button calls it. Rejects with `busy` while a build runs.
#[tauri::command]
pub async fn install_update(app: AppHandle, state: State<'_, AppState>) -> ApiResult<()> {
    let guard = state.try_busy()?;
    let state = state.inner().clone();
    let sink = TauriSink(app.clone());
    blocking(move || {
        let _guard = guard;
        service::install_update(&state, &Curl, &sink)
    })
    .await?;
    // Let the window show that it restarts, then quit.
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(800));
        app.exit(0);
    });
    Ok(())
}
