//! The logic behind the commands, as plain functions over a [`Context`].
//!
//! Nothing here knows about Tauri windows: events go through an [`EventSink`] and the CLI's operations
//! (`doppel_cli::ops`) do the real work, so everything can be tested with a fake backend.

use std::path::{Path, PathBuf};
use std::time::Duration;

use doppel_cli::icon::IconChoice;
use doppel_cli::inspect::{self, KEY_INSTANCE_ID, MAIN_BINARY, OFFICIAL_BUNDLE_ID};
use doppel_cli::ops::create::CreateRequest;
use doppel_cli::ops::edit::{BadgeChange, ConfigDirChange as OpsConfigDirChange, EditRequest};
use doppel_cli::ops::rebuild::{RebuildOptions, Selector};
use doppel_cli::ops::{
    self, adopt, delete, doctor, edit, list, login, rebuild, restore, settings, signing,
};
use doppel_cli::{CliError, Context};
use doppel_core::{
    BaseApp, BuildStep, ColorPair, DEFAULT_MAX_INSTANCES, IconKind, IconSpec, Instance,
    InstanceStrategy, LocalSigningStatus, OFFICIAL_APP_NAME, Settings, SigningChoice, Version,
};
use doppel_icons::{IconStyle, RgbaImage};

use crate::error::{ApiError, ApiResult, ErrorCode};
use crate::events::{
    BuildFailed, BuildFinished, BuildProgress, Event, EventSink, Operation, UpdateProgress,
};
use crate::state::{AppState, BaseIconCache};
use crate::types::{
    AppStatus, BaseInfo, BuildResult, ConfigDirChange, CreateInstanceRequest, DeleteResult,
    DoctorReport, EditInstanceRequest, InstanceList, InstanceRef, InstanceView, KeptProfileView,
    LoginPlan, LoginResult, OfficialApp, PresetInfo, QuitItem, RebuildItem, RebuildSummary,
    SettingsView, SetupSigningResult, SigningIdentity, SigningStatus,
};
use crate::updater::{self, Fetch, Location, UpdateCheck, UpdatePhase};

/// Size of the live icon preview, in pixels.
pub const PREVIEW_SIZE: u32 = 256;
/// Where the download page of Claude Desktop is.
pub const DOWNLOAD_URL: &str = "https://claude.ai/download";

// ---------------------------------------------------------------------------------------------
// Status
// ---------------------------------------------------------------------------------------------

/// The status of the app: the base Claude app, the instance count and the signing identity.
pub fn status(ctx: &Context) -> ApiResult<AppStatus> {
    let settings = ctx.settings()?;
    let (base, base_error) = match ctx.require_base() {
        Ok(base) => (
            Some(BaseInfo {
                path: base.path,
                version: base.version.to_string(),
            }),
            None,
        ),
        Err(CliError::BaseMissing) => (None, None),
        Err(other) => (None, Some(other.to_string())),
    };
    let instance_count = ctx.store.list()?.len();
    let max_instances = settings.effective_max_instances();
    Ok(AppStatus {
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        platform: std::env::consts::OS.to_owned(),
        supported: true,
        strategy: ctx.platform().strategy(),
        can_create: base.is_some() && instance_count < max_instances,
        base,
        base_error,
        instance_count,
        max_instances,
        signing: signing_status(ctx, &settings),
    })
}

/// The status on an operating system that cannot manage instances yet.
#[must_use]
pub fn unsupported_status() -> AppStatus {
    AppStatus {
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        platform: std::env::consts::OS.to_owned(),
        supported: false,
        strategy: InstanceStrategy::BundleCopy,
        base: None,
        base_error: None,
        instance_count: 0,
        max_instances: DEFAULT_MAX_INSTANCES,
        can_create: false,
        signing: SigningStatus {
            choice: settings::format_signing(&SigningChoice::default()),
            ready: false,
            local_identity_exists: false,
            local: LocalSigningStatus::Missing,
            message: Some("Managing instances is not supported on this system yet.".to_owned()),
        },
    }
}

fn signing_status(ctx: &Context, settings: &Settings) -> SigningStatus {
    let choice = settings::format_signing(&settings.signing);
    if !ctx.platform().strategy().signs_instances() {
        // Nothing is ever signed, so nothing is missing.
        return SigningStatus {
            choice,
            ready: true,
            local_identity_exists: false,
            local: LocalSigningStatus::Missing,
            message: None,
        };
    }
    let local = match ctx.platform().local_signing_status() {
        Ok(local) => local,
        Err(e) => {
            return SigningStatus {
                choice,
                ready: settings.signing == SigningChoice::AdHoc,
                local_identity_exists: false,
                local: LocalSigningStatus::Missing,
                message: Some(format!("cannot read the signing certificate: {e}")),
            };
        }
    };
    let identities = match ctx.platform().signing_identities() {
        Ok(list) => list,
        Err(e) => {
            return SigningStatus {
                choice,
                ready: settings.signing == SigningChoice::AdHoc,
                local_identity_exists: local.sha1().is_some(),
                local,
                message: Some(format!("cannot list the code-signing identities: {e}")),
            };
        }
    };
    let (ready, message) = signing::assess(&settings.signing, &local, &identities);
    SigningStatus {
        choice,
        ready,
        local_identity_exists: local.sha1().is_some(),
        local,
        message,
    }
}

/// The signing status on its own (for the Settings page and the first-run card).
pub fn signing_state(ctx: &Context) -> ApiResult<SigningStatus> {
    let settings = ctx.settings()?;
    Ok(signing_status(ctx, &settings))
}

/// Creates the "Doppel Local Signing" certificate, or adds its trust again. Explicit and user-initiated: only
/// the "Set up signing" button calls it. macOS shows its password dialog; the caller holds the build lock so no
/// build signs while the certificate changes.
pub fn setup_local_signing(ctx: &Context, renew: bool) -> ApiResult<SetupSigningResult> {
    let outcome = signing::setup(ctx, renew)?;
    Ok(SetupSigningResult {
        action: outcome.action,
        signing: signing_state(ctx)?,
    })
}

/// Every code-signing identity of the keychain.
pub fn signing_identities(ctx: &Context) -> ApiResult<Vec<SigningIdentity>> {
    Ok(ctx.platform().signing_identities()?)
}

// ---------------------------------------------------------------------------------------------
// Instances
// ---------------------------------------------------------------------------------------------

fn running(ctx: &Context, id: &str) -> bool {
    ctx.store
        .find(id)
        .ok()
        .and_then(|instance| ctx.platform().is_running(&instance).ok())
        .unwrap_or(false)
}

/// The instances with their status and whether they are running, plus the official app when it is installed.
pub fn list_instances(ctx: &Context) -> ApiResult<InstanceList> {
    // Looked for once: on macOS that runs Spotlight, and the list is refreshed every few seconds.
    let base = ctx.require_base().ok();
    let report = list::list_against(ctx, base.as_ref().map(|b| b.version.clone()))?;
    let max_instances = ctx.settings()?.effective_max_instances();
    let instances = report
        .entries
        .into_iter()
        .map(|entry| InstanceView {
            running: running(ctx, &entry.id),
            entry,
        })
        .collect();
    Ok(InstanceList {
        base_version: report.base_version.map(|v| v.to_string()),
        max_instances,
        official: base.map(|base| official_app(ctx, base)),
        instances,
    })
}

/// The official app for the list.
fn official_app(ctx: &Context, base: BaseApp) -> OfficialApp {
    OfficialApp {
        name: OFFICIAL_APP_NAME.to_owned(),
        running: ctx.platform().is_base_running(&base).unwrap_or(false),
        version: base.version.to_string(),
        path: base.path,
    }
}

/// Opens the official Claude app on its own profile, or brings it to the front. Nothing about it is changed.
pub fn open_official(ctx: &Context) -> ApiResult<()> {
    let base = ctx.require_base()?;
    ctx.launch_official(&base)?;
    Ok(())
}

/// Asks the official Claude app the card shows to quit, as its own Quit would: unsaved work is its to handle. Only
/// that app: on Windows, not the other edition. Nothing about it is changed.
pub fn quit_official(ctx: &Context) -> ApiResult<()> {
    let base = ctx.require_base()?;
    ctx.quit_base(&base)?;
    Ok(())
}

fn instance_view(ctx: &Context, id: &str) -> ApiResult<InstanceView> {
    let entry = list::list(ctx)?
        .entries
        .into_iter()
        .find(|entry| entry.id == id)
        .ok_or_else(|| ApiError::new(ErrorCode::NotFound, format!("no instance matches {id}")))?;
    Ok(InstanceView {
        running: running(ctx, id),
        entry,
    })
}

fn instance_ref(instance: &Instance) -> InstanceRef {
    InstanceRef {
        id: instance.id.to_string(),
        slug: instance.slug.clone(),
        name: instance.name.clone(),
    }
}

fn progress<'a>(sink: &'a dyn EventSink, key: &'a str) -> impl FnMut(BuildStep) + 'a {
    move |step| sink.emit(Event::Progress(BuildProgress::new(key, step)))
}

/// Emits `build-finished` or `build-failed` for `result` and passes it on.
fn report(
    sink: &dyn EventSink,
    key: &str,
    operation: Operation,
    result: ApiResult<BuildResult>,
) -> ApiResult<BuildResult> {
    match &result {
        Ok(result) => sink.emit(Event::Finished(BuildFinished {
            instance_key: key.to_owned(),
            operation,
            result: result.clone(),
        })),
        Err(error) => sink.emit(Event::Failed(BuildFailed {
            instance_key: key.to_owned(),
            operation,
            error: error.clone(),
        })),
    }
    result
}

/// Creates and builds an instance. Emits `build-progress`, then `build-finished` or `build-failed`.
pub fn create_instance(
    ctx: &Context,
    sink: &dyn EventSink,
    request: CreateInstanceRequest,
) -> ApiResult<BuildResult> {
    let key = request.name.clone();
    let result = create_inner(ctx, sink, &key, request);
    report(sink, &key, Operation::Create, result)
}

fn create_inner(
    ctx: &Context,
    sink: &dyn EventSink,
    key: &str,
    request: CreateInstanceRequest,
) -> ApiResult<BuildResult> {
    let outcome = ops::create::create(
        ctx,
        CreateRequest {
            name: request.name,
            icon: request.icon.unwrap_or_default(),
            update_check: request.update_check,
            claude_config_dir: request
                .claude_config_dir
                .filter(|dir| !dir.trim().is_empty())
                .map(PathBuf::from),
            launch: request.launch,
        },
        &mut progress(sink, key),
    )?;
    Ok(BuildResult {
        instance: instance_view(ctx, &outcome.instance.id.to_string())?,
        warnings: outcome.warnings,
        rebuilt: true,
    })
}

/// What changes in the icon when `wanted` replaces the icon of `old`: a new body (colors or image), and the badge.
fn icon_change(old: &IconSpec, wanted: &IconSpec) -> (Option<IconChoice>, BadgeChange) {
    let body = (wanted.kind != old.kind).then(|| match &wanted.kind {
        IconKind::Preset { bg, star } => IconChoice::Colors(ColorPair {
            bg: *bg,
            star: *star,
        }),
        IconKind::Custom { png_path } => IconChoice::Image(png_path.clone()),
    });
    let badge = match (&wanted.badge, &old.badge) {
        (new, old) if new == old => BadgeChange::Keep,
        (Some(text), _) => BadgeChange::Set(text.clone()),
        (None, _) => BadgeChange::Clear,
    };
    (body, badge)
}

/// Changes an instance, rebuilding it when the name or the icon changed. Events as for [`create_instance`].
pub fn edit_instance(
    ctx: &Context,
    sink: &dyn EventSink,
    key: &str,
    request: EditInstanceRequest,
) -> ApiResult<BuildResult> {
    let result = edit_inner(ctx, sink, key, request);
    report(sink, key, Operation::Edit, result)
}

fn edit_inner(
    ctx: &Context,
    sink: &dyn EventSink,
    key: &str,
    request: EditInstanceRequest,
) -> ApiResult<BuildResult> {
    let old = ctx.store.find(key)?;
    let (icon, badge) = request
        .icon
        .as_ref()
        .map_or((None, BadgeChange::Keep), |wanted| {
            icon_change(&old.icon, wanted)
        });
    let outcome = edit::edit(
        ctx,
        key,
        EditRequest {
            name: request.name,
            icon,
            badge,
            update_check: request.update_check,
            claude_config_dir: match request.claude_config_dir {
                ConfigDirChange::Keep => OpsConfigDirChange::Keep,
                ConfigDirChange::Set { path } => OpsConfigDirChange::Set(PathBuf::from(path)),
                ConfigDirChange::Clear => OpsConfigDirChange::Clear,
            },
        },
        &mut progress(sink, key),
    )?;
    Ok(BuildResult {
        instance: instance_view(ctx, &outcome.instance.id.to_string())?,
        warnings: outcome.warnings,
        rebuilt: outcome.rebuilt,
    })
}

/// Adopts a hand-made copy of Claude (`app`) and rebuilds it with the launcher, keeping its login and data.
/// Events as for [`create_instance`], keyed by the path that was passed.
pub fn adopt_instance(ctx: &Context, sink: &dyn EventSink, app: &Path) -> ApiResult<BuildResult> {
    let key = app.display().to_string();
    let result = adopt_inner(ctx, sink, &key, app);
    report(sink, &key, Operation::Adopt, result)
}

fn adopt_inner(
    ctx: &Context,
    sink: &dyn EventSink,
    key: &str,
    app: &Path,
) -> ApiResult<BuildResult> {
    let outcome = adopt::adopt(ctx, app, None, &mut progress(sink, key))?;
    Ok(BuildResult {
        instance: instance_view(ctx, &outcome.instance.id.to_string())?,
        warnings: outcome.warnings,
        rebuilt: true,
    })
}

/// Rebuilds one instance from the installed Claude app; `launch` opens it afterwards. Unlike the launcher's own
/// rebuild, it does not wait for a running instance to exit: a running instance is reported as an error.
pub fn rebuild_instance(
    ctx: &Context,
    sink: &dyn EventSink,
    key: &str,
    launch: bool,
) -> ApiResult<BuildResult> {
    let result = rebuild_one(ctx, sink, key, key, launch);
    report(sink, key, Operation::Rebuild, result)
}

fn rebuild_one(
    ctx: &Context,
    sink: &dyn EventSink,
    key: &str,
    event_key: &str,
    launch: bool,
) -> ApiResult<BuildResult> {
    let options = RebuildOptions {
        launch,
        wait: Duration::ZERO,
        ..RebuildOptions::default()
    };
    let outcome = rebuild::rebuild(ctx, key, &options, &mut progress(sink, event_key))?;
    Ok(BuildResult {
        instance: instance_view(ctx, &outcome.instance.id.to_string())?,
        warnings: outcome.warnings,
        rebuilt: true,
    })
}

/// Rebuilds every instance built from an older Claude, one after the other. Each one emits its own events
/// (keyed by its id); a failure does not stop the rest.
pub fn rebuild_outdated(ctx: &Context, sink: &dyn EventSink) -> ApiResult<RebuildSummary> {
    let targets = rebuild::targets(ctx, &Selector::Outdated)?;
    let mut items = Vec::with_capacity(targets.len());
    for instance in targets {
        let id = instance.id.to_string();
        let result = rebuild_one(ctx, sink, &id, &id, false);
        let result = report(sink, &id, Operation::RebuildOutdated, result);
        items.push(match result {
            Ok(done) => RebuildItem {
                id,
                name: instance.name,
                ok: true,
                warnings: done.warnings,
                error: None,
            },
            Err(error) => RebuildItem {
                id,
                name: instance.name,
                ok: false,
                warnings: Vec::new(),
                error: Some(error),
            },
        });
    }
    Ok(RebuildSummary { items })
}

/// Deletes an instance: its app and, unless `keep_data`, its data (both go to the Trash). When the data is kept
/// the instance is remembered and `restorable` says so (see [`restore_kept_profile`]).
pub fn delete_instance(ctx: &Context, key: &str, keep_data: bool) -> ApiResult<DeleteResult> {
    let outcome = delete::delete(ctx, key, keep_data)?;
    Ok(DeleteResult {
        data_kept: outcome.data_kept,
        restorable: outcome.kept_profile.is_some(),
        warnings: outcome.warnings,
    })
}

/// The instances that were deleted with their login and data kept, oldest first.
pub fn list_kept_profiles(ctx: &Context) -> ApiResult<Vec<KeptProfileView>> {
    Ok(restore::kept(ctx)?)
}

/// Registers a kept profile (`key` is its id, slug or name) as an instance again, with the same slug, bundle id
/// and data folder, and builds it. `name` replaces the recorded name. Events as for [`create_instance`], keyed by
/// `key`.
pub fn restore_kept_profile(
    ctx: &Context,
    sink: &dyn EventSink,
    key: &str,
    name: Option<&str>,
) -> ApiResult<BuildResult> {
    let result = restore_inner(ctx, sink, key, name);
    report(sink, key, Operation::Restore, result)
}

fn restore_inner(
    ctx: &Context,
    sink: &dyn EventSink,
    key: &str,
    name: Option<&str>,
) -> ApiResult<BuildResult> {
    let outcome = restore::restore(ctx, key, name, &mut progress(sink, key))?;
    Ok(BuildResult {
        instance: instance_view(ctx, &outcome.instance.id.to_string())?,
        warnings: outcome.warnings,
        rebuilt: true,
    })
}

/// Drops a kept profile. Only the record goes: the data folder stays on disk.
pub fn forget_kept_profile(ctx: &Context, key: &str) -> ApiResult<()> {
    restore::forget(ctx, key)?;
    Ok(())
}

/// Opens an instance.
pub fn open_instance(ctx: &Context, key: &str) -> ApiResult<()> {
    let instance = ctx.store.find(key)?;
    ctx.launch(&instance)?;
    Ok(())
}

/// Asks an instance to quit.
pub fn quit_instance(ctx: &Context, key: &str) -> ApiResult<()> {
    let instance = ctx.store.find(key)?;
    ctx.quit(&instance)?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Login
// ---------------------------------------------------------------------------------------------

/// Works out which running apps a login would quit. Nothing is changed.
pub fn login_plan(ctx: &Context, key: &str) -> ApiResult<LoginPlan> {
    let plan = login::login_plan(ctx, key)?;
    Ok(LoginPlan {
        mode: plan.mode,
        target: instance_ref(&plan.target),
        to_quit: plan
            .to_quit
            .iter()
            .map(|item| QuitItem {
                label: item.label.clone(),
                official: item.official(),
            })
            .collect(),
    })
}

/// Quits the apps of the plan and opens the instance. Call it after the user confirmed the plan.
///
/// `confirmed` are the labels the user saw in the plan. If the plan now contains an app that was not among them
/// (something started in the meantime), nothing is quit and the error is `plan_changed`.
pub fn login_execute(
    ctx: &Context,
    key: &str,
    confirmed: Option<&[String]>,
) -> ApiResult<LoginResult> {
    let plan = login::login_plan(ctx, key)?;
    if let Some(confirmed) = confirmed {
        if let Some(extra) = plan
            .to_quit
            .iter()
            .find(|item| !confirmed.contains(&item.label))
        {
            return Err(ApiError::new(
                ErrorCode::PlanChanged,
                format!(
                    "{} is now running too. Review the plan and confirm again.",
                    extra.label
                ),
            ));
        }
    }
    let outcome = login::login_execute(ctx, &plan)?;
    Ok(LoginResult {
        quit: outcome.quit,
        target: instance_ref(&outcome.target),
    })
}

/// Hands a pasted sign-in link to an instance.
pub fn login_paste(ctx: &Context, key: &str, link: &str) -> ApiResult<()> {
    login::paste_link(ctx, key, link)?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Doctor and settings
// ---------------------------------------------------------------------------------------------

/// Runs every check of `doppel doctor`. A report with failed checks is still a successful call.
pub fn run_doctor(ctx: &Context) -> ApiResult<DoctorReport> {
    Ok(doctor::doctor(ctx)?)
}

/// The settings.
pub fn get_settings(ctx: &Context) -> ApiResult<SettingsView> {
    Ok(settings::get(ctx)?)
}

/// Changes one setting (`base-app-path`, `signing`, `max-instances`, `default-update-check`,
/// `check-app-updates`).
///
/// A `base-app-path` other than `auto` goes through [`pick_base_app`], so it is validated.
pub fn set_setting(ctx: &Context, key: &str, value: &str) -> ApiResult<SettingsView> {
    if key == "base-app-path" && !matches!(value.trim(), "" | "auto" | "none") {
        pick_base_app(ctx, Path::new(value.trim()))?;
        return get_settings(ctx);
    }
    Ok(settings::set(ctx, key, value)?)
}

// ---------------------------------------------------------------------------------------------
// Base app
// ---------------------------------------------------------------------------------------------

/// Checks that `path` is the official Claude app (and not a Doppel instance) and reads its version.
pub fn validate_base_app(path: &Path) -> ApiResult<BaseInfo> {
    let dict = inspect::read_plist(path)
        .map_err(|_| ApiError::invalid(format!("{} is not an app bundle", path.display())))?;
    if dict.contains_key(KEY_INSTANCE_ID) {
        return Err(ApiError::invalid(format!(
            "{} is a Doppel instance, not the official Claude app",
            path.display()
        )));
    }
    if inspect::plist_string(&dict, "CFBundleIdentifier").as_deref() != Some(OFFICIAL_BUNDLE_ID) {
        return Err(ApiError::invalid(format!(
            "{} is not Claude Desktop (its bundle id is not {OFFICIAL_BUNDLE_ID})",
            path.display()
        )));
    }
    if !inspect::macos_binary(path, MAIN_BINARY).is_file() {
        return Err(ApiError::invalid(format!(
            "{} has no Contents/MacOS/{MAIN_BINARY}",
            path.display()
        )));
    }
    let version = inspect::plist_string(&dict, "CFBundleShortVersionString")
        .ok_or_else(|| ApiError::invalid(format!("{} has no version", path.display())))?;
    let version = Version::parse(&version)?;
    Ok(BaseInfo {
        path: path.to_path_buf(),
        version: version.to_string(),
    })
}

/// Validates the app the user picked as the base and saves it in the settings.
pub fn pick_base_app(ctx: &Context, path: &Path) -> ApiResult<BaseInfo> {
    let path = ops::expand_path(path)?;
    if ctx.platform().strategy().needs_rebuild_on_update() {
        let base = validate_base_app(&path)?;
        ctx.store
            .update_settings(|s| s.base_app_path = Some(path.clone()))?;
        return Ok(base);
    }
    let base = ctx.platform().validate_base(&path)?;
    settings::use_base(ctx, &base)?;
    Ok(BaseInfo {
        path: base.path,
        version: base.version.to_string(),
    })
}

// ---------------------------------------------------------------------------------------------
// Icons
// ---------------------------------------------------------------------------------------------

/// The built-in color presets (the source of truth is `doppel-icons`).
#[must_use]
pub fn list_presets() -> Vec<PresetInfo> {
    doppel_icons::PRESETS
        .iter()
        .map(|preset| PresetInfo {
            id: preset.id.to_owned(),
            label: preset.name.to_owned(),
            bg: preset.bg.to_hex(),
            star: preset.star.to_hex(),
        })
        .collect()
}

/// The icon file of the base app (`CFBundleIconFile`, `electron.icns` by default).
fn base_icon_file(base_app: &Path) -> PathBuf {
    let name = inspect::read_plist(base_app)
        .ok()
        .and_then(|dict| inspect::plist_string(&dict, "CFBundleIconFile"))
        .unwrap_or_else(|| "electron".to_owned());
    let name = if name.ends_with(".icns") {
        name
    } else {
        format!("{name}.icns")
    };
    base_app.join("Contents").join("Resources").join(name)
}

fn render_style(spec: &IconSpec) -> IconStyle {
    match &spec.kind {
        IconKind::Preset { bg, star } => IconStyle::Preset {
            bg: doppel_icons::Rgb::new(bg.r, bg.g, bg.b),
            star: doppel_icons::Rgb::new(star.r, star.g, star.b),
        },
        IconKind::Custom { png_path } => IconStyle::Custom {
            path: png_path.clone(),
        },
    }
}

/// The icon of the installed official app, decoded once and cached.
fn base_icon_image(ctx: &Context, cache: &BaseIconCache) -> ApiResult<std::sync::Arc<RgbaImage>> {
    let app = ctx.require_base()?;
    if ctx.platform().strategy().needs_rebuild_on_update() {
        cache.get(&base_icon_file(&app.path))
    } else {
        cache.get(&ctx.platform().base_icon(&app)?)
    }
}

/// Renders the icon as a [`PREVIEW_SIZE`] px PNG, base64-encoded (no `data:` prefix).
///
/// A preset is recolored from the icon of the base app, which is decoded once and cached; a custom image does
/// not need the base app.
pub fn preview_icon(ctx: &Context, cache: &BaseIconCache, spec: &IconSpec) -> ApiResult<String> {
    let base: std::sync::Arc<RgbaImage> = match &spec.kind {
        IconKind::Preset { .. } => base_icon_image(ctx, cache)?,
        IconKind::Custom { .. } => std::sync::Arc::new(RgbaImage::new(1, 1)),
    };
    let render_spec = doppel_icons::IconSpec {
        style: render_style(spec),
        badge: spec.badge.clone(),
    };
    let rendered = doppel_icons::render(&render_spec, &base)?;
    Ok(doppel_icons::to_png_base64(&rendered, PREVIEW_SIZE)?)
}

/// The icon of the official app as it is, unchanged, as a [`PREVIEW_SIZE`] px PNG, base64-encoded (no `data:`
/// prefix). Read from the installed app; nothing is written.
pub fn official_icon(ctx: &Context, cache: &BaseIconCache) -> ApiResult<String> {
    let icon = base_icon_image(ctx, cache)?;
    Ok(doppel_icons::to_png_base64(&icon, PREVIEW_SIZE)?)
}

// ---------------------------------------------------------------------------------------------
// Updates of Doppel for Claude itself
// ---------------------------------------------------------------------------------------------

/// Compares the latest GitHub release with this app and remembers, in `state`, what an update would install.
pub fn check_for_update(
    state: &AppState,
    fetch: &dyn Fetch,
    location: Location,
) -> ApiResult<UpdateCheck> {
    let current = semver::Version::parse(env!("CARGO_PKG_VERSION"))
        .map_err(|e| ApiError::failed(format!("the version of this app is not valid: {e}")))?;
    let suffix = updater::asset_suffix(std::env::consts::OS, std::env::consts::ARCH);
    let (check, pending) =
        updater::check(fetch, &current, suffix, location).map_err(ApiError::failed)?;
    state.set_pending_update(pending);
    Ok(check)
}

/// Installs what the last [`check_for_update`] found (events: `update-progress`). The caller holds the build lock
/// and quits the app when this returns `Ok`: the new version opens once this process ends.
pub fn install_update(state: &AppState, fetch: &dyn Fetch, sink: &dyn EventSink) -> ApiResult<()> {
    if !updater::self_update_allowed() {
        return Err(ApiError::new(
            ErrorCode::Unsupported,
            "Doppel does not update itself in tests.",
        ));
    }
    let pending = state.pending_update().ok_or_else(|| {
        ApiError::invalid("There is no update to install. Check for updates first.")
    })?;
    let phase = |phase| sink.emit(Event::UpdateProgress(UpdateProgress { phase }));
    updater::install(fetch, &pending, &phase).map_err(ApiError::failed)?;
    state.set_pending_update(None);
    phase(UpdatePhase::Restarting);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use base64::Engine as _;
    use doppel_core::{LocalSigningAction, Rgb, palette};

    use super::*;
    use crate::testing::{Env, FakeFetch, Recorder, fake_claude_app, write_plist};

    fn create_request(name: &str) -> CreateInstanceRequest {
        CreateInstanceRequest {
            name: name.to_owned(),
            icon: None,
            update_check: None,
            claude_config_dir: None,
            launch: false,
        }
    }

    fn made(env: &Env, name: &str) -> BuildResult {
        create_instance(&env.ctx(), &Recorder::default(), create_request(name)).unwrap()
    }

    #[test]
    fn test_contexts_never_post_desktop_notifications() {
        // `cfg!(test)` in doppel-cli does not reach this crate, so every context the tests open must be quiet:
        // a rebuild or delete here would otherwise run `osascript` on the screen of whoever runs the tests.
        let env = Env::new();
        assert!(!env.ctx().notifications);
        assert!(
            !env.ctx().dry_run,
            "quiet, not dry-run: the real code paths still run"
        );
    }

    #[test]
    fn status_without_claude_asks_for_the_welcome_screen() {
        let env = Env::with_base(None);
        let status = status(&env.ctx()).unwrap();
        assert_eq!(status.base, None);
        assert_eq!(status.base_error, None);
        assert!(!status.can_create);
        assert_eq!(status.instance_count, 0);
        assert_eq!(status.max_instances, 10);
        assert!(status.supported);
    }

    #[test]
    fn status_with_claude_reports_the_app_the_count_and_the_limit() {
        let env = Env::new();
        let before = status(&env.ctx()).unwrap();
        let base = before.base.unwrap();
        assert_eq!(base.version, "2.0.0");
        assert_eq!(base.path, env.claude);
        assert!(before.can_create);

        env.ctx()
            .store
            .update_settings(|s| s.max_instances = 1)
            .unwrap();
        made(&env, "Work");
        let after = status(&env.ctx()).unwrap();
        assert_eq!(after.instance_count, 1);
        assert_eq!(after.max_instances, 1);
        assert!(!after.can_create, "the limit is reached");
    }

    #[test]
    fn status_reports_the_signing_identity() {
        let env = Env::new();
        let missing = status(&env.ctx()).unwrap().signing;
        assert_eq!(missing.choice, "doppel-local");
        assert!(!missing.ready && !missing.local_identity_exists);
        assert_eq!(missing.local, LocalSigningStatus::Missing);
        assert!(missing.message.unwrap().contains("doppel signing setup"));

        let untrusted = LocalSigningStatus::Untrusted {
            sha1: "A".repeat(40),
        };
        env.log.lock().unwrap().local_signing = Some(untrusted.clone());
        let status_untrusted = status(&env.ctx()).unwrap().signing;
        assert!(!status_untrusted.ready && status_untrusted.local_identity_exists);
        assert_eq!(status_untrusted.local, untrusted);

        let present = LocalSigningStatus::Present {
            sha1: "A".repeat(40),
            expires: Some("2046-12-02".into()),
        };
        env.log.lock().unwrap().local_signing = Some(present.clone());
        let ready = status(&env.ctx()).unwrap().signing;
        assert!(ready.ready && ready.local_identity_exists);
        assert_eq!(ready.message, None);
        assert_eq!(ready.local, present);

        set_setting(&env.ctx(), "signing", "identity:nope").unwrap();
        let other = status(&env.ctx()).unwrap().signing;
        assert_eq!(other.choice, "identity:nope");
        assert!(!other.ready && other.local_identity_exists);

        set_setting(&env.ctx(), "signing", "adhoc").unwrap();
        let adhoc = status(&env.ctx()).unwrap().signing;
        assert!(adhoc.ready && adhoc.message.unwrap().contains("last resort"));
    }

    #[test]
    fn the_signing_status_json_has_the_local_state_tag() {
        let env = Env::new();
        let json = serde_json::to_value(signing_state(&env.ctx()).unwrap()).unwrap();
        assert_eq!(json["local"], serde_json::json!({"state": "missing"}));
        assert_eq!(json["ready"], false);
        env.log.lock().unwrap().local_signing = Some(LocalSigningStatus::Untrusted {
            sha1: "A".repeat(40),
        });
        let json = serde_json::to_value(signing_state(&env.ctx()).unwrap()).unwrap();
        assert_eq!(json["local"]["state"], "untrusted");
    }

    #[test]
    fn setup_creates_the_certificate_and_then_builds_can_sign() {
        let env = Env::new();
        assert!(!signing_state(&env.ctx()).unwrap().ready);
        let result = setup_local_signing(&env.ctx(), false).unwrap();
        assert_eq!(result.action, LocalSigningAction::Created);
        assert!(result.signing.ready);
        assert!(matches!(
            result.signing.local,
            LocalSigningStatus::Present { .. }
        ));
        // Running it again never creates another one.
        let again = setup_local_signing(&env.ctx(), false).unwrap();
        assert_eq!(again.action, LocalSigningAction::AlreadyReady);
        assert_eq!(again.signing.local, result.signing.local);
        let json = serde_json::to_value(&again).unwrap();
        assert_eq!(json["action"], "already_ready");
        assert_eq!(json["signing"]["ready"], true);
    }

    #[test]
    fn setup_repairs_an_untrusted_certificate_and_reports_a_cancelled_dialog() {
        let env = Env::new();
        env.log.lock().unwrap().local_signing = Some(LocalSigningStatus::Untrusted {
            sha1: "E".repeat(40),
        });
        env.log.lock().unwrap().setup_error = Some("the password dialog was cancelled".to_owned());
        let err = setup_local_signing(&env.ctx(), false).unwrap_err();
        assert!(err.message.contains("cancelled"), "{err:?}");
        assert!(!signing_state(&env.ctx()).unwrap().ready, "nothing changed");

        env.log.lock().unwrap().setup_error = None;
        let result = setup_local_signing(&env.ctx(), false).unwrap();
        assert_eq!(result.action, LocalSigningAction::TrustRepaired);
        assert_eq!(result.signing.local.sha1(), Some("E".repeat(40).as_str()));
    }

    #[test]
    fn the_unsupported_status_cannot_create() {
        let status = unsupported_status();
        assert!(!status.supported && !status.can_create && !status.signing.ready);
    }

    #[test]
    fn list_shows_instances_with_their_running_state() {
        let env = Env::new();
        assert!(list_instances(&env.ctx()).unwrap().instances.is_empty());
        let work = made(&env, "Work");
        made(&env, "Home");
        env.log.lock().unwrap().running = vec![work.instance.entry.app_path.clone()];

        let list = list_instances(&env.ctx()).unwrap();
        assert_eq!(list.base_version.as_deref(), Some("2.0.0"));
        assert_eq!(list.max_instances, 10);
        let names: Vec<_> = list
            .instances
            .iter()
            .map(|i| i.entry.name.as_str())
            .collect();
        assert_eq!(names, ["Work", "Home"]);
        assert!(list.instances[0].running);
        assert!(!list.instances[1].running);
        // The JSON keeps the CLI's fields and adds `running` at the same level.
        let json = serde_json::to_value(&list.instances[0]).unwrap();
        assert_eq!(json["slug"], "work");
        assert_eq!(json["running"], true);
        assert_eq!(json["icon"]["type"], "preset");
    }

    #[test]
    fn the_official_app_is_listed_apart_and_does_not_count_as_an_instance() {
        let env = Env::new();
        env.ctx()
            .store
            .update_settings(|s| s.max_instances = 1)
            .unwrap();
        let list = list_instances(&env.ctx()).unwrap();
        assert!(list.instances.is_empty());
        let official = list.official.unwrap();
        assert_eq!(official.name, "Claude");
        assert_eq!(official.version, "2.0.0");
        assert_eq!(official.path, env.claude);
        assert!(!official.running);
        let json = serde_json::to_value(list_instances(&env.ctx()).unwrap()).unwrap();
        assert_eq!(json["official"]["name"], "Claude");
        assert_eq!(json["official"]["running"], false);

        // It takes no slot: with a limit of one, the first instance can still be made.
        let before = status(&env.ctx()).unwrap();
        assert_eq!(before.instance_count, 0);
        assert!(before.can_create);
        made(&env, "Work");
        assert_eq!(status(&env.ctx()).unwrap().instance_count, 1);

        // Its running state is its own, not that of an instance.
        env.log.lock().unwrap().running = vec![env.claude.clone()];
        let list = list_instances(&env.ctx()).unwrap();
        assert!(list.official.unwrap().running);
        assert!(!list.instances[0].running);
    }

    #[test]
    fn without_claude_there_is_no_official_app_to_list_or_open() {
        let env = Env::with_base(None);
        assert_eq!(list_instances(&env.ctx()).unwrap().official, None);
        let error = open_official(&env.ctx()).unwrap_err();
        assert_eq!(error.code, ErrorCode::ClaudeMissing);
        let error = official_icon(&env.ctx(), env.state.base_icons()).unwrap_err();
        assert_eq!(error.code, ErrorCode::ClaudeMissing);
        assert!(env.events().is_empty(), "{:?}", env.events());
    }

    #[test]
    fn opening_the_official_app_goes_to_the_backend_and_never_launches_an_instance() {
        let env = Env::new();
        made(&env, "Work");
        env.log.lock().unwrap().events.clear();
        open_official(&env.ctx()).unwrap();
        assert_eq!(
            env.events(),
            [format!("launch official {}", env.claude.display())]
        );
        // Nothing about it was recorded as an instance.
        assert_eq!(status(&env.ctx()).unwrap().instance_count, 1);
    }

    #[test]
    fn quitting_the_official_app_goes_to_the_backend_and_never_quits_an_instance() {
        let env = Env::new();
        made(&env, "Work");
        env.log.lock().unwrap().events.clear();
        quit_official(&env.ctx()).unwrap();
        assert_eq!(
            env.events(),
            [format!("quit official {}", env.claude.display())]
        );
    }

    #[test]
    fn without_claude_there_is_no_official_app_to_quit() {
        let env = Env::with_base(None);
        let error = quit_official(&env.ctx()).unwrap_err();
        assert_eq!(error.code, ErrorCode::ClaudeMissing);
        assert!(env.events().is_empty(), "{:?}", env.events());
    }

    #[test]
    fn the_official_icon_is_the_installed_icon_unchanged() {
        let env = Env::new();
        let image = decode(&official_icon(&env.ctx(), env.state.base_icons()).unwrap());
        assert_eq!((image.width(), image.height()), (256, 256));
        // The orange body and the white cross of the fake Claude icon, not recolored.
        let rgba = image.to_rgba8();
        let body = rgba.get_pixel(30, 30);
        assert!(
            body[0].abs_diff(217) < 6 && body[1].abs_diff(119) < 6 && body[2].abs_diff(87) < 6,
            "{body:?}"
        );
        let cross = rgba.get_pixel(128, 128);
        assert!(
            cross[0] > 245 && cross[1] > 245 && cross[2] > 245,
            "{cross:?}"
        );
    }

    #[test]
    fn settings_round_trip_through_the_store() {
        let env = Env::new();
        let defaults = get_settings(&env.ctx()).unwrap();
        assert_eq!(defaults.max_instances, 10);
        set_setting(&env.ctx(), "max-instances", "4").unwrap();
        set_setting(&env.ctx(), "default-update-check", "off").unwrap();
        set_setting(&env.ctx(), "signing", "adhoc").unwrap();
        let view = get_settings(&env.ctx()).unwrap();
        assert_eq!(view.max_instances, 4);
        assert!(!view.default_update_check);
        assert_eq!(view.signing, "adhoc");

        let bad = set_setting(&env.ctx(), "max-instances", "99").unwrap_err();
        assert_eq!(bad.code, ErrorCode::Invalid);
        let unknown = set_setting(&env.ctx(), "nope", "1").unwrap_err();
        assert_eq!(unknown.code, ErrorCode::Invalid);
        assert_eq!(get_settings(&env.ctx()).unwrap().max_instances, 4);
    }

    #[test]
    fn the_base_app_path_setting_is_validated_and_can_be_reset() {
        let env = Env::new();
        let wrong = env.dir.path().join("Other.app");
        write_plist(&wrong, &[("CFBundleIdentifier", "com.example.other")]);
        let error =
            set_setting(&env.ctx(), "base-app-path", &wrong.display().to_string()).unwrap_err();
        assert_eq!(error.code, ErrorCode::Invalid);
        assert_eq!(get_settings(&env.ctx()).unwrap().base_app_path, None);

        let ok = set_setting(
            &env.ctx(),
            "base-app-path",
            &env.claude.display().to_string(),
        )
        .unwrap();
        assert_eq!(ok.base_app_path.as_deref(), Some(env.claude.as_path()));
        let reset = set_setting(&env.ctx(), "base-app-path", "auto").unwrap();
        assert_eq!(reset.base_app_path, None);
    }

    #[test]
    fn pick_base_app_accepts_claude_and_saves_it() {
        let env = Env::new();
        let elsewhere = env.dir.path().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        let app = fake_claude_app(&elsewhere, "3.1.4");
        let info = pick_base_app(&env.ctx(), &app).unwrap();
        assert_eq!(info.version, "3.1.4");
        assert_eq!(info.path, app);
        assert_eq!(
            env.ctx().settings().unwrap().base_app_path.as_deref(),
            Some(app.as_path())
        );
    }

    #[test]
    fn pick_base_app_rejects_other_apps_instances_and_non_bundles() {
        let env = Env::new();
        let root = env.dir.path();

        let other = root.join("Notes.app");
        write_plist(&other, &[("CFBundleIdentifier", "com.example.notes")]);
        let error = pick_base_app(&env.ctx(), &other).unwrap_err();
        assert_eq!(error.code, ErrorCode::Invalid);
        assert!(error.message.contains("not Claude Desktop"), "{error}");

        // A Doppel instance: Claude-derived, with the marker key, whatever its bundle id says.
        let instance = root.join("Work.app");
        write_plist(
            &instance,
            &[
                ("CFBundleIdentifier", "com.anthropic.claudefordesktop"),
                ("CFBundleShortVersionString", "2.0.0"),
                ("DoppelInstanceId", "6f1a5c0e-0000-4000-8000-000000000000"),
            ],
        );
        std::fs::create_dir_all(instance.join("Contents/MacOS")).unwrap();
        std::fs::write(instance.join("Contents/MacOS/Claude"), "x").unwrap();
        let error = pick_base_app(&env.ctx(), &instance).unwrap_err();
        assert!(error.message.contains("Doppel instance"), "{error}");

        let derived = root.join("Personal.app");
        write_plist(
            &derived,
            &[
                (
                    "CFBundleIdentifier",
                    "com.anthropic.claudefordesktop.personal",
                ),
                ("CFBundleShortVersionString", "2.0.0"),
            ],
        );
        assert!(pick_base_app(&env.ctx(), &derived).is_err());

        let plain = root.join("folder");
        std::fs::create_dir_all(&plain).unwrap();
        let error = pick_base_app(&env.ctx(), &plain).unwrap_err();
        assert!(error.message.contains("not an app bundle"), "{error}");

        // Nothing was saved by the failures.
        assert_eq!(env.ctx().settings().unwrap().base_app_path, None);
    }

    fn decode(png_base64: &str) -> image::DynamicImage {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(png_base64)
            .unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).unwrap()
    }

    #[test]
    fn preview_icon_returns_a_256_px_png_and_caches_the_base_icon() {
        let env = Env::new();
        let cache = env.state.base_icons();
        assert!(!cache.is_loaded());
        let spec = IconSpec::preset(palette::BLUE_WHITE).with_badge("W");
        let image = decode(&preview_icon(&env.ctx(), cache, &spec).unwrap());
        assert_eq!((image.width(), image.height()), (256, 256));
        assert!(cache.is_loaded());

        // The preset's background color shows up (the corner of the body, away from the cross).
        let rgba = image.to_rgba8();
        let probe = rgba.get_pixel(60, 60);
        assert!(
            probe[0].abs_diff(0x3B) < 6
                && probe[1].abs_diff(0x6F) < 6
                && probe[2].abs_diff(0xD8) < 6,
            "{probe:?}"
        );

        // A second render reuses the cached icon (and gives the same picture).
        let again = decode(&preview_icon(&env.ctx(), cache, &spec).unwrap());
        assert_eq!(again.to_rgba8(), rgba);
    }

    #[test]
    fn preview_icon_works_for_custom_images_without_claude() {
        let env = Env::with_base(None);
        let picture = env.dir.path().join("pic.png");
        image::RgbaImage::from_fn(40, 20, |x, y| {
            image::Rgba([x as u8 * 6, y as u8 * 12, 90, 255])
        })
        .save(&picture)
        .unwrap();
        let spec = IconSpec::custom(&picture).with_badge("12");
        let image = decode(&preview_icon(&env.ctx(), env.state.base_icons(), &spec).unwrap());
        assert_eq!((image.width(), image.height()), (256, 256));
        assert!(!env.state.base_icons().is_loaded());
    }

    #[test]
    fn preview_icon_reports_bad_input() {
        let env = Env::new();
        let cache = env.state.base_icons();
        let bad_badge = IconSpec::default().with_badge("toolong");
        assert_eq!(
            preview_icon(&env.ctx(), cache, &bad_badge)
                .unwrap_err()
                .code,
            ErrorCode::Invalid
        );
        let missing = IconSpec::custom(env.dir.path().join("nope.png"));
        assert_eq!(
            preview_icon(&env.ctx(), cache, &missing).unwrap_err().code,
            ErrorCode::Invalid
        );
        let no_claude = Env::with_base(None);
        let error = preview_icon(
            &no_claude.ctx(),
            no_claude.state.base_icons(),
            &IconSpec::default(),
        )
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::ClaudeMissing);
    }

    #[test]
    fn presets_are_the_icon_crates_list() {
        let presets = list_presets();
        assert_eq!(presets.len(), doppel_icons::PRESETS.len());
        assert_eq!(presets[0].id, "white-orange");
        assert_eq!(presets[0].bg, "#FAF9F5");
        assert_eq!(presets[0].star, "#D97757");
        for (info, entry) in presets.iter().zip(doppel_core::palette::ALL) {
            assert_eq!(info.id, entry.id);
            assert_eq!(info.label, entry.label);
            assert_eq!(Rgb::from_hex(&info.bg).unwrap(), entry.colors.bg);
        }
    }

    #[test]
    fn create_emits_progress_then_finished() {
        let env = Env::new();
        let sink = Recorder::default();
        let result = create_instance(&env.ctx(), &sink, create_request("Work")).unwrap();
        assert_eq!(result.instance.entry.name, "Work");
        assert_eq!(result.warnings, ["fake warning"]);
        assert!(result.rebuilt);
        assert_eq!(
            sink.names(),
            [
                "build-progress",
                "build-progress",
                "build-progress",
                "build-progress",
                "build-finished"
            ]
        );

        let events = sink.0.lock().unwrap();
        let first = events[0].payload();
        assert_eq!(first["instanceKey"], "Work");
        assert_eq!(first["step"], "validate");
        assert_eq!(first["index"], 0);
        assert_eq!(first["total"], 10);
        assert_eq!(first["label"], "Validating");
        let finished = events.last().unwrap().payload();
        assert_eq!(finished["operation"], "create");
        assert_eq!(finished["result"]["instance"]["slug"], "work");
    }

    #[test]
    fn a_missing_claude_app_fails_with_claude_missing_and_a_failed_event() {
        let env = Env::with_base(None);
        let sink = Recorder::default();
        let error = create_instance(&env.ctx(), &sink, create_request("Work")).unwrap_err();
        assert_eq!(error.code, ErrorCode::ClaudeMissing);
        assert_eq!(sink.names(), ["build-failed"]);
        let payload = sink.0.lock().unwrap()[0].payload();
        assert_eq!(payload["error"]["code"], "claude_missing");
        assert_eq!(payload["operation"], "create");
        assert!(env.ctx().store.list().unwrap().is_empty());
    }

    #[test]
    fn a_failed_build_is_reported_and_leaves_nothing() {
        let env = Env::new();
        env.log.lock().unwrap().fail_builds = true;
        let sink = Recorder::default();
        let error = create_instance(&env.ctx(), &sink, create_request("Work")).unwrap_err();
        assert_eq!(error.code, ErrorCode::Failed);
        assert_eq!(sink.names().last(), Some(&"build-failed"));
        assert!(env.ctx().store.list().unwrap().is_empty());
    }

    #[test]
    fn invalid_requests_map_to_invalid() {
        let env = Env::new();
        let error = create_instance(&env.ctx(), &Recorder::default(), create_request("Claude"))
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Invalid);
        let error = edit_instance(
            &env.ctx(),
            &Recorder::default(),
            "ghost",
            EditInstanceRequest::default(),
        )
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
    }

    #[test]
    fn edit_rebuilds_for_name_icon_and_config_dir_but_not_for_the_update_check() {
        // Absolute on every platform (a bare `/cfg/work` gets a drive prefix on Windows).
        let config_dir = std::env::temp_dir().join("doppel-test-cfg-work");
        let env = Env::new();
        made(&env, "Work");

        // The update check only lives in the store: no build, no progress.
        let sink = Recorder::default();
        let store_only = edit_instance(
            &env.ctx(),
            &sink,
            "work",
            EditInstanceRequest {
                update_check: Some(false),
                ..EditInstanceRequest::default()
            },
        )
        .unwrap();
        assert!(!store_only.rebuilt);
        assert!(!store_only.instance.entry.update_check);
        assert_eq!(sink.names(), ["build-finished"]);

        // The Claude Code folder is also written into the app, so it rebuilds and reports progress.
        let sink = Recorder::default();
        let with_dir = edit_instance(
            &env.ctx(),
            &sink,
            "work",
            EditInstanceRequest {
                claude_config_dir: ConfigDirChange::Set {
                    path: config_dir.display().to_string(),
                },
                ..EditInstanceRequest::default()
            },
        )
        .unwrap();
        assert!(with_dir.rebuilt);
        assert_eq!(
            with_dir.instance.entry.claude_config_dir.as_deref(),
            Some(config_dir.as_path())
        );
        assert!(
            sink.names().contains(&"build-progress"),
            "{:?}",
            sink.names()
        );
        assert_eq!(env.events(), ["build Work", "build Work"]);

        // The same icon sent back changes nothing, a new color rebuilds.
        let same = EditInstanceRequest {
            icon: Some(IconSpec::default()),
            ..EditInstanceRequest::default()
        };
        let error = edit_instance(&env.ctx(), &Recorder::default(), "work", same).unwrap_err();
        assert_eq!(error.code, ErrorCode::Invalid);
        assert!(error.message.contains("nothing to change"), "{error}");

        let sink = Recorder::default();
        let recolored = edit_instance(
            &env.ctx(),
            &sink,
            "work",
            EditInstanceRequest {
                icon: Some(IconSpec::preset(palette::GREEN_WHITE).with_badge("G")),
                ..EditInstanceRequest::default()
            },
        )
        .unwrap();
        assert!(recolored.rebuilt);
        assert_eq!(recolored.instance.entry.icon.badge.as_deref(), Some("G"));
        assert!(sink.names().contains(&"build-progress"));

        let cleared = edit_instance(
            &env.ctx(),
            &Recorder::default(),
            "work",
            EditInstanceRequest {
                icon: Some(IconSpec::preset(palette::GREEN_WHITE)),
                claude_config_dir: ConfigDirChange::Clear,
                ..EditInstanceRequest::default()
            },
        )
        .unwrap();
        assert_eq!(cleared.instance.entry.icon.badge, None);
        assert_eq!(cleared.instance.entry.claude_config_dir, None);
    }

    #[test]
    fn icon_changes_separate_the_body_from_the_badge() {
        let old = IconSpec::preset(palette::WHITE_ORANGE).with_badge("A");
        let (body, badge) = icon_change(&old, &old.clone());
        assert!(body.is_none() && badge == BadgeChange::Keep);
        let (body, badge) = icon_change(&old, &IconSpec::preset(palette::WHITE_ORANGE));
        assert!(body.is_none() && badge == BadgeChange::Clear);
        let wanted = IconSpec::custom("/img/a.png").with_badge("B");
        let (body, badge) = icon_change(&old, &wanted);
        assert!(matches!(body, Some(IconChoice::Image(_))));
        assert_eq!(badge, BadgeChange::Set("B".into()));
    }

    /// A hand-made copy of Claude: a wrapper script, `Claude-bin` and a bundle id below the official one.
    /// Hand-made wrapper copies are a macOS thing; the fixture uses Unix paths, so it only runs on Unix.
    #[cfg(unix)]
    fn legacy_copy(dir: &Path, file: &str, bundle_id: &str) -> PathBuf {
        let app = dir.join(file);
        write_plist(&app, &[("CFBundleIdentifier", bundle_id)]);
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::write(
            app.join("Contents/MacOS/Claude"),
            "#!/bin/bash\nexec \"$(dirname \"$0\")/Claude-bin\" --user-data-dir=\"/data/Claude-Legacy\" \"$@\"\n",
        )
        .unwrap();
        std::fs::write(
            app.join("Contents/MacOS/Claude-bin"),
            [0xCF, 0xFA, 0xED, 0xFE],
        )
        .unwrap();
        app
    }

    #[cfg(unix)]
    #[test]
    fn adopt_takes_over_a_copy_and_emits_progress_then_finished() {
        let env = Env::new();
        let app = legacy_copy(
            &env.ctx().apps_dir,
            "Claude Legacy.app",
            "com.anthropic.claudefordesktop.legacytest",
        );
        let sink = Recorder::default();
        let result = adopt_instance(&env.ctx(), &sink, &app).unwrap();
        assert!(result.rebuilt);
        assert_eq!(result.instance.entry.slug, "legacytest");
        assert_eq!(result.instance.entry.name, "Claude Legacy");
        assert_eq!(result.instance.entry.app_path, app);
        assert_eq!(
            result.instance.entry.data_dir,
            Path::new("/data/Claude-Legacy")
        );
        assert_eq!(list_instances(&env.ctx()).unwrap().instances.len(), 1);
        assert_eq!(sink.names().last(), Some(&"build-finished"));
        let events = sink.0.lock().unwrap();
        let payload = events.last().unwrap().payload();
        assert_eq!(payload["operation"], "adopt");
        assert_eq!(payload["instanceKey"], app.display().to_string());
        assert_eq!(
            events[0].payload()["instanceKey"],
            app.display().to_string()
        );
    }

    #[cfg(unix)]
    #[test]
    fn adopt_reports_what_is_wrong_with_the_app() {
        let env = Env::new();
        let sink = Recorder::default();
        let missing = env.dir.path().join("Nope.app");
        let error = adopt_instance(&env.ctx(), &sink, &missing).unwrap_err();
        assert_eq!(error.code, ErrorCode::Invalid);
        assert!(error.message.contains("not an app bundle"), "{error}");
        assert_eq!(sink.names(), ["build-failed"]);
        assert_eq!(sink.0.lock().unwrap()[0].payload()["operation"], "adopt");

        // The official app is not a copy.
        let error = adopt_instance(&env.ctx(), &Recorder::default(), &env.claude).unwrap_err();
        assert_eq!(error.code, ErrorCode::Invalid);
        assert!(error.message.contains("official Claude app"), "{error}");
        assert!(list_instances(&env.ctx()).unwrap().instances.is_empty());

        // Without the official app there is nothing to rebuild from.
        let none = Env::with_base(None);
        let app = legacy_copy(
            &none.ctx().apps_dir,
            "Claude Legacy.app",
            "com.anthropic.claudefordesktop.legacytest",
        );
        let error = adopt_instance(&none.ctx(), &Recorder::default(), &app).unwrap_err();
        assert_eq!(error.code, ErrorCode::ClaudeMissing);
    }

    #[test]
    fn rebuild_instance_emits_events_and_can_launch() {
        let env = Env::new();
        made(&env, "Work");
        let sink = Recorder::default();
        let result = rebuild_instance(&env.ctx(), &sink, "work", true).unwrap();
        assert!(result.rebuilt);
        assert_eq!(sink.names().last(), Some(&"build-finished"));
        assert_eq!(
            sink.0.lock().unwrap().last().unwrap().payload()["operation"],
            "rebuild"
        );
        assert_eq!(env.events(), ["build Work", "build Work", "launch Work"]);
    }

    #[test]
    fn rebuild_outdated_attempts_every_outdated_instance() {
        let env = Env::new();
        let a = made(&env, "Alpha").instance.entry.id;
        let b = made(&env, "Beta").instance.entry.id;
        made(&env, "Gamma");
        for id in [&a, &b] {
            env.ctx()
                .store
                .update(id.parse().unwrap(), |i| {
                    i.built_from_version = Some(Version::parse("1.0.0").unwrap());
                    Ok(())
                })
                .unwrap();
        }
        let listed = list_instances(&env.ctx()).unwrap();
        assert_eq!(
            listed.instances[0].entry.base_version.as_deref(),
            Some("2.0.0")
        );
        env.log.lock().unwrap().events.clear();

        let sink = Recorder::default();
        let summary = rebuild_outdated(&env.ctx(), &sink).unwrap();
        assert_eq!(summary.items.len(), 2);
        assert!(
            summary
                .items
                .iter()
                .all(|item| item.ok && item.error.is_none())
        );
        assert_eq!(env.events(), ["build Alpha", "build Beta"]);
        let keys: Vec<String> = sink
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|e| e.name() == "build-finished")
            .map(|e| e.payload()["instanceKey"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(keys, [a, b]);
        assert!(
            rebuild_outdated(&env.ctx(), &Recorder::default())
                .unwrap()
                .items
                .is_empty()
        );
    }

    #[test]
    fn rebuild_outdated_keeps_going_after_a_failure() {
        let env = Env::new();
        for name in ["Alpha", "Beta"] {
            let id = made(&env, name).instance.entry.id;
            env.ctx()
                .store
                .update(id.parse().unwrap(), |i| {
                    i.built_from_version = Some(Version::parse("1.0.0").unwrap());
                    Ok(())
                })
                .unwrap();
        }
        env.log.lock().unwrap().fail_builds = true;
        let sink = Recorder::default();
        let summary = rebuild_outdated(&env.ctx(), &sink).unwrap();
        assert!(summary.items.iter().all(|item| !item.ok));
        assert_eq!(
            summary.items[0].error.as_ref().unwrap().code,
            ErrorCode::Failed
        );
        assert_eq!(
            sink.names()
                .iter()
                .filter(|n| **n == "build-failed")
                .count(),
            2
        );
    }

    #[test]
    fn delete_open_and_quit_go_through_the_backend() {
        let env = Env::new();
        made(&env, "Work");
        open_instance(&env.ctx(), "work").unwrap();
        quit_instance(&env.ctx(), "Work").unwrap();
        let deleted = delete_instance(&env.ctx(), "work", true).unwrap();
        assert!(deleted.data_kept);
        assert!(!deleted.restorable, "no data folder was ever created");
        assert_eq!(
            env.events(),
            [
                "build Work",
                "launch Work",
                "quit Work",
                "delete Work keep_data=true"
            ]
        );
        assert!(list_instances(&env.ctx()).unwrap().instances.is_empty());
        assert_eq!(
            delete_instance(&env.ctx(), "work", false).unwrap_err().code,
            ErrorCode::NotFound
        );
        assert_eq!(
            open_instance(&env.ctx(), "work").unwrap_err().code,
            ErrorCode::NotFound
        );
    }

    /// Creates an instance, gives it a data folder and deletes it keeping the data.
    fn deleted_keeping_data(env: &Env, name: &str) -> doppel_core::Instance {
        let instance = env
            .ctx()
            .store
            .find(&made(env, name).instance.entry.id)
            .unwrap();
        fs::create_dir_all(&instance.data_dir).unwrap();
        fs::write(instance.data_dir.join("session"), "login").unwrap();
        let deleted = delete_instance(&env.ctx(), &instance.slug, true).unwrap();
        assert!(deleted.restorable);
        instance
    }

    #[test]
    fn a_deleted_instance_with_kept_data_can_be_listed_restored_and_forgotten() {
        let env = Env::new();
        let before = deleted_keeping_data(&env, "Work");
        deleted_keeping_data(&env, "Play");

        let kept = list_kept_profiles(&env.ctx()).unwrap();
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].slug, "work");
        assert!(kept[0].data_exists);
        assert_eq!(kept[0].data_dir, before.data_dir);
        assert!(list_instances(&env.ctx()).unwrap().instances.is_empty());

        let sink = Recorder::default();
        let restored = restore_kept_profile(&env.ctx(), &sink, "work", None).unwrap();
        assert!(restored.rebuilt);
        let entry = &restored.instance.entry;
        assert_eq!(entry.slug, before.slug);
        assert_eq!(entry.bundle_id, before.bundle_id);
        assert_eq!(entry.data_dir, before.data_dir);
        let names = sink.names();
        assert_eq!(names.last(), Some(&"build-finished"), "{names:?}");
        assert!(names.contains(&"build-progress"), "{names:?}");
        let finished = sink.0.lock().unwrap();
        let Some(Event::Finished(done)) = finished.last() else {
            panic!("build-finished expected")
        };
        assert_eq!(done.operation, Operation::Restore);
        assert_eq!(done.instance_key, "work");
        drop(finished);
        assert_eq!(list_kept_profiles(&env.ctx()).unwrap().len(), 1);
        assert_eq!(list_instances(&env.ctx()).unwrap().instances.len(), 1);

        forget_kept_profile(&env.ctx(), "play").unwrap();
        assert!(list_kept_profiles(&env.ctx()).unwrap().is_empty());
        assert!(
            before.data_dir.join("session").is_file(),
            "restoring and forgetting never touch the data"
        );
        assert_eq!(
            forget_kept_profile(&env.ctx(), "play").unwrap_err().code,
            ErrorCode::NotFound
        );
    }

    #[test]
    fn a_failed_restore_reports_the_failure_and_keeps_the_profile() {
        let env = Env::new();
        deleted_keeping_data(&env, "Work");
        env.log.lock().unwrap().fail_builds = true;
        let sink = Recorder::default();
        let error = restore_kept_profile(&env.ctx(), &sink, "work", None).unwrap_err();
        assert!(error.message.contains("failed on purpose"), "{error}");
        assert_eq!(sink.names().last(), Some(&"build-failed"));
        assert_eq!(list_kept_profiles(&env.ctx()).unwrap().len(), 1);
        assert!(list_instances(&env.ctx()).unwrap().instances.is_empty());
    }

    #[test]
    fn restore_maps_its_refusals_to_api_errors() {
        let env = Env::new();
        let before = deleted_keeping_data(&env, "Work");
        let unknown =
            restore_kept_profile(&env.ctx(), &Recorder::default(), "nope", None).unwrap_err();
        assert_eq!(unknown.code, ErrorCode::NotFound);

        let bad_name =
            restore_kept_profile(&env.ctx(), &Recorder::default(), "work", Some("Claude"))
                .unwrap_err();
        assert_eq!(bad_name.code, ErrorCode::Invalid);

        fs::remove_dir_all(&before.data_dir).unwrap();
        let kept = list_kept_profiles(&env.ctx()).unwrap();
        assert!(!kept[0].data_exists);
        let missing =
            restore_kept_profile(&env.ctx(), &Recorder::default(), "work", None).unwrap_err();
        assert_eq!(missing.code, ErrorCode::Invalid);
        assert!(missing.message.contains("data folder"), "{missing}");
        assert_eq!(list_kept_profiles(&env.ctx()).unwrap().len(), 1);

        let no_claude = Env::with_base(None);
        let error =
            restore_kept_profile(&no_claude.ctx(), &Recorder::default(), "work", None).unwrap_err();
        assert_eq!(error.code, ErrorCode::ClaudeMissing);
    }

    #[test]
    fn login_plans_the_apps_to_quit_and_refuses_a_stale_confirmation() {
        let env = Env::new();
        made(&env, "Work");
        let other = made(&env, "Home");

        let quiet = login_plan(&env.ctx(), "work").unwrap();
        assert_eq!(quiet.target.slug, "work");
        assert!(quiet.to_quit.is_empty());

        env.log.lock().unwrap().running = vec![other.instance.entry.app_path.clone()];
        let plan = login_plan(&env.ctx(), "work").unwrap();
        assert_eq!(plan.to_quit.len(), 1);
        assert_eq!(plan.to_quit[0].label, "Home");
        assert!(!plan.to_quit[0].official);

        // The user confirmed an empty plan, but Home is running now: nothing is quit.
        let stale = login_execute(&env.ctx(), "work", Some(&[])).unwrap_err();
        assert_eq!(stale.code, ErrorCode::PlanChanged);
        assert!(!env.events().iter().any(|e| e.starts_with("quit")));

        let done = login_execute(&env.ctx(), "work", Some(&["Home".to_owned()])).unwrap();
        assert_eq!(done.quit, ["Home"]);
        assert_eq!(done.target.name, "Work");
        assert_eq!(
            env.events()[env.events().len() - 2..],
            ["quit Home", "launch Work"]
        );

        // Without a confirmation list the plan is executed as it is.
        let again = login_execute(&env.ctx(), "work", None).unwrap();
        assert_eq!(again.quit, ["Home"]);
    }

    #[test]
    fn doctor_runs_without_failing_the_call() {
        let env = Env::new();
        made(&env, "Work");
        let report = run_doctor(&env.ctx()).unwrap();
        assert!(!report.checks.is_empty());
    }

    #[test]
    fn signing_identities_come_from_the_backend() {
        let env = Env::new();
        assert!(signing_identities(&env.ctx()).unwrap().is_empty());
        env.log.lock().unwrap().identities = vec![SigningIdentity {
            name: "Example".into(),
            sha1: "B".repeat(40),
        }];
        assert_eq!(signing_identities(&env.ctx()).unwrap()[0].name, "Example");
    }

    #[test]
    fn the_build_lock_allows_one_build_at_a_time() {
        let env = Env::new();
        let first = env.state.try_busy().unwrap();
        let second = env.state.try_busy().unwrap_err();
        assert_eq!(second.code, ErrorCode::Busy);
        assert_eq!(serde_json::to_value(&second).unwrap()["code"], "busy");
        // A clone of the state shares the lock.
        assert_eq!(
            env.state.clone().try_busy().unwrap_err().code,
            ErrorCode::Busy
        );
        drop(first);
        let again = env.state.try_busy();
        assert!(again.is_ok());
    }

    #[test]
    fn the_build_lock_is_held_across_threads_and_freed_by_a_finished_build() {
        let env = Env::new();
        let guard = env.state.try_busy().unwrap();
        let state = env.state.clone();
        let blocked = std::thread::spawn(move || state.try_busy().map(|_| ()))
            .join()
            .unwrap();
        assert_eq!(blocked.unwrap_err().code, ErrorCode::Busy);
        let state = env.state.clone();
        let worker = std::thread::spawn(move || {
            let _guard = guard;
            state.try_busy().is_err()
        });
        assert!(worker.join().unwrap());
        assert!(
            env.state.try_busy().is_ok(),
            "the guard dropped with its thread"
        );
    }

    // ---- updates of the app ---------------------------------------------------------------------

    fn release_sums(version: &str) -> String {
        let hash = "0".repeat(64);
        [
            "_aarch64.app.zip",
            "_aarch64.dmg",
            "_x64-setup.exe",
            "_arm64-setup.exe",
        ]
        .iter()
        .map(|suffix| format!("{hash}  Doppel-for-Claude_{version}{suffix}\n"))
        .collect()
    }

    #[test]
    fn a_check_remembers_what_an_update_would_install() {
        let env = Env::new();
        let fetch = FakeFetch::with_latest(&release_sums("99.0.0"));
        let location = Location::MacBundle(PathBuf::from("Doppel for Claude.app"));
        let check = check_for_update(&env.state, &fetch, location).unwrap();
        assert!(check.available);
        assert_eq!(check.current_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(check.latest_version, "99.0.0");
        let release_has_file =
            updater::asset_suffix(std::env::consts::OS, std::env::consts::ARCH).is_some();
        assert_eq!(env.state.pending_update().is_some(), release_has_file);

        // Up to date: nothing to install any more.
        let fetch = FakeFetch::with_latest(&release_sums(env!("CARGO_PKG_VERSION")));
        let check = check_for_update(&env.state, &fetch, Location::Manual(String::new())).unwrap();
        assert!(!check.available);
        assert!(env.state.pending_update().is_none());

        let error = check_for_update(
            &env.state,
            &FakeFetch::default(),
            Location::Manual(String::new()),
        )
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::Failed);
    }

    #[test]
    fn the_app_never_installs_an_update_in_tests() {
        let env = Env::new();
        let fetch = FakeFetch::with_latest(&release_sums("99.0.0"));
        check_for_update(
            &env.state,
            &fetch,
            Location::WindowsDir(PathBuf::from("app")),
        )
        .unwrap();
        let sink = Recorder::default();
        let error = install_update(&env.state, &fetch, &sink).unwrap_err();
        assert_eq!(error.code, ErrorCode::Unsupported);
        assert!(sink.names().is_empty());
        assert_eq!(
            fetch.asked.lock().unwrap().len(),
            1,
            "only the check went out"
        );
    }

    #[test]
    fn update_progress_has_its_event() {
        let event = Event::UpdateProgress(UpdateProgress {
            phase: UpdatePhase::Downloading,
        });
        assert_eq!(event.name(), "update-progress");
        assert_eq!(
            event.payload(),
            serde_json::json!({ "phase": "downloading" })
        );
    }
}
