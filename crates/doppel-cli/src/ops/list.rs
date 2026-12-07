//! `doppel list`: the instances with their status.

use std::path::PathBuf;

use doppel_core::{IconSpec, Instance, InstanceHealth, Platform, Version};
use serde::Serialize;

use crate::context::Context;
use crate::error::Result;
use crate::inspect;

/// How an instance is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Built from the installed Claude version (or a newer version was skipped).
    UpToDate,
    /// The installed Claude is newer than what the instance was built from.
    Outdated,
    /// The app is not where the store says it is.
    MissingApp,
    /// The app exists but is not a working Doppel instance (for example the launcher is missing).
    Broken,
}

impl Status {
    /// The text `doppel list` prints.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::UpToDate => "up to date",
            Self::Outdated => "outdated",
            Self::MissingApp => "missing app",
            Self::Broken => "broken",
        }
    }
}

/// One row of the list. The JSON form of this struct is the stable output of `doppel list --json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ListEntry {
    /// Instance id (UUID).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Immutable slug.
    pub slug: String,
    /// Bundle identifier.
    pub bundle_id: String,
    /// Where the app is.
    pub app_path: PathBuf,
    /// The `--user-data-dir`.
    pub data_dir: PathBuf,
    /// Claude version the instance was built from.
    pub built_from_version: Option<String>,
    /// Version of the installed official Claude app (`None` when it is not installed).
    pub base_version: Option<String>,
    /// Version the user chose to skip.
    pub skipped_version: Option<String>,
    /// Status.
    pub status: Status,
    /// Why the instance is [`Status::Broken`].
    pub status_detail: Option<String>,
    /// Whether the launcher offers to update on open.
    pub update_check: bool,
    /// `CLAUDE_CONFIG_DIR` of the instance, if isolated.
    pub claude_config_dir: Option<PathBuf>,
    /// Icon description.
    pub icon: IconSpec,
}

/// The result of [`list`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListReport {
    /// Version of the installed official Claude app, if any.
    pub base_version: Option<Version>,
    /// One entry per instance, in creation order.
    pub entries: Vec<ListEntry>,
}

/// Computes the status of one instance. `base` is the installed Claude version, if known. A copy is inspected as an
/// app bundle; a shortcut is checked by its backend and is never outdated.
#[must_use]
pub fn status_of(
    platform: &dyn Platform,
    instance: &Instance,
    base: Option<&Version>,
) -> (Status, Option<String>) {
    if !platform.strategy().needs_rebuild_on_update() {
        return match platform.health(instance) {
            Ok(InstanceHealth::Healthy) => (Status::UpToDate, None),
            Ok(InstanceHealth::MissingApp) => (Status::MissingApp, None),
            Ok(InstanceHealth::Broken(why)) => (Status::Broken, Some(why)),
            Err(e) => (Status::Broken, Some(e.to_string())),
        };
    }
    let app = &instance.app_path;
    if app.symlink_metadata().is_err() {
        return (Status::MissingApp, None);
    }
    if let Err(why) = inspect::quick_health(app, &instance.id.to_string()) {
        return (Status::Broken, Some(why));
    }
    match base {
        Some(base) if instance.is_outdated(base) => (Status::Outdated, None),
        _ => (Status::UpToDate, None),
    }
}

/// Lists every instance with its status.
pub fn list(ctx: &Context) -> Result<ListReport> {
    list_against(ctx, ctx.require_base().ok().map(|base| base.version))
}

/// Like [`list`], with the version of the installed Claude already known (`None`: not installed), for a caller
/// that looked for the app itself.
pub fn list_against(ctx: &Context, base_version: Option<Version>) -> Result<ListReport> {
    let entries = ctx
        .store
        .list()?
        .iter()
        .map(|instance| {
            let (status, status_detail) =
                status_of(ctx.platform(), instance, base_version.as_ref());
            ListEntry {
                id: instance.id.to_string(),
                name: instance.name.clone(),
                slug: instance.slug.clone(),
                bundle_id: instance.bundle_id.clone(),
                app_path: instance.app_path.clone(),
                data_dir: instance.data_dir.clone(),
                built_from_version: instance.built_from_version.as_ref().map(|v| v.to_string()),
                base_version: base_version.as_ref().map(ToString::to_string),
                skipped_version: instance.skipped_version.as_ref().map(ToString::to_string),
                status,
                status_detail,
                update_check: instance.update_check,
                claude_config_dir: instance.claude_config_dir.clone(),
                icon: instance.icon.clone(),
            }
        })
        .collect();
    Ok(ListReport {
        base_version,
        entries,
    })
}

#[cfg(test)]
mod tests {
    use super::super::create::{CreateRequest, create};
    use super::super::testing::Env;
    use super::*;

    #[test]
    fn a_shortcut_is_checked_by_its_backend_and_is_never_outdated() {
        let env = Env::new();
        env.log.lock().unwrap().package_family = Some("Claude_x".to_owned());
        let request = CreateRequest {
            name: "Work".to_owned(),
            icon: IconSpec::default(),
            update_check: None,
            claude_config_dir: None,
            launch: false,
        };
        let made = create(&env.ctx, request, &mut |_| {}).unwrap().instance;
        let newer = Version::parse("99.0.0").unwrap();
        // No bundle, Info.plist or launcher is looked for.
        let status = |base| status_of(env.ctx.platform(), &made, base);
        assert_eq!(status(Some(&newer)), (Status::UpToDate, None));
        std::fs::remove_dir_all(&made.app_path).unwrap();
        assert_eq!(status(None), (Status::MissingApp, None));
    }
}
