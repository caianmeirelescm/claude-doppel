//! `doppel create`: add an instance to the store and build it.

use std::path::PathBuf;

use doppel_core::{BuildStep, IconSpec, Instance, NewInstance, Placement, validate_name};

use crate::context::Context;
use crate::error::{CliError, Result};
use crate::icon;

use super::{Progress, build_instance, expand_path};

/// What to create.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateRequest {
    /// Display name (also the app's file name).
    pub name: String,
    /// Icon. A custom image is copied into the Doppel home.
    pub icon: IconSpec,
    /// `None` uses the `default_update_check` setting.
    pub update_check: Option<bool>,
    /// `CLAUDE_CONFIG_DIR` for the instance, to isolate Claude Code and Cowork.
    pub claude_config_dir: Option<PathBuf>,
    /// Open the instance when it is ready.
    pub launch: bool,
}

/// What [`create`] produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateOutcome {
    /// The new instance, as stored.
    pub instance: Instance,
    /// Non-fatal problems of the build.
    pub warnings: Vec<String>,
    /// Whether the instance was opened.
    pub launched: bool,
}

/// Creates and builds an instance.
///
/// The instance is added to the store first (which enforces the name rules and the maximum number of
/// instances) and removed again if the build fails, so a failure leaves nothing behind.
pub fn create(
    ctx: &Context,
    request: CreateRequest,
    progress: Progress<'_>,
) -> Result<CreateOutcome> {
    ctx.require_base()?;
    let name = validate_name(&request.name).map_err(doppel_core::Error::from)?;
    let target = ctx.app_path_for(&name);
    if target.symlink_metadata().is_ok() {
        return Err(CliError::invalid(format!(
            "{} already exists. Choose another name, or use `doppel adopt` to import an existing copy.",
            target.display()
        )));
    }
    let mut spec = request.icon;
    if let Some(badge) = &spec.badge {
        spec.badge = Some(icon::validate_badge(badge)?);
    }
    let claude_config_dir = request
        .claude_config_dir
        .as_deref()
        .map(expand_path)
        .transpose()?;

    let instance = ctx.store.add(NewInstance {
        name,
        icon: spec,
        update_check: request.update_check,
        claude_config_dir,
        placement: Placement::Derived {
            app_path: target,
            data: ctx.data_layout(),
        },
    })?;

    match finish(ctx, &instance, progress) {
        Ok((instance, warnings)) => {
            let launched = request.launch;
            if launched {
                ctx.launch(&instance)?;
            }
            Ok(CreateOutcome {
                instance,
                warnings,
                launched,
            })
        }
        Err(error) => {
            // Undo: the instance must not stay in the store without an app.
            if let Ok(Some(current)) = ctx.store.get(instance.id) {
                icon::discard_managed(&ctx.home_dir(), &current.icon);
            }
            let _ = ctx.store.remove(instance.id);
            Err(error)
        }
    }
}

/// Stores a custom image, then builds.
fn finish(
    ctx: &Context,
    instance: &Instance,
    progress: Progress<'_>,
) -> Result<(Instance, Vec<String>)> {
    let mut instance = instance.clone();
    if let doppel_core::IconKind::Custom { png_path } = &instance.icon.kind {
        let stored = icon::persist_custom(&ctx.home_dir(), &instance.slug, png_path)?;
        instance = ctx.store.update(instance.id, |i| {
            i.icon.kind = doppel_core::IconKind::Custom {
                png_path: stored.clone(),
            };
            Ok(())
        })?;
    }
    progress(BuildStep::Validate);
    build_instance(ctx, ctx.platform(), &instance, progress)
}

#[cfg(test)]
mod tests {
    use super::super::testing::Env;
    use super::*;

    fn request(name: &str) -> CreateRequest {
        CreateRequest {
            name: name.to_owned(),
            icon: IconSpec::default(),
            update_check: None,
            claude_config_dir: None,
            launch: false,
        }
    }

    #[test]
    fn create_adds_builds_and_records_the_version() {
        let env = Env::new();
        let mut steps = Vec::new();
        let outcome = create(&env.ctx, request("Work"), &mut |s| steps.push(s)).unwrap();
        let stored = env.ctx.store.find("work").unwrap();
        assert_eq!(stored.app_path, env.ctx.apps_dir.join("Work.app"));
        assert_eq!(stored.built_from_version.unwrap().as_str(), "2.0.0");
        assert_eq!(stored.slug, "work");
        assert!(stored.update_check);
        assert_eq!(outcome.warnings, ["fake warning"]);
        assert!(!outcome.launched);
        assert!(steps.contains(&BuildStep::Done));
        assert!(env.ctx.apps_dir.join("Work.app").is_dir());
        assert_eq!(env.events(), ["build Work"]);
    }

    #[test]
    fn a_failed_build_removes_the_store_entry() {
        let env = Env::new();
        env.log.lock().unwrap().fail_builds = true;
        let err = create(&env.ctx, request("Work"), &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains("failed on purpose"), "{err}");
        assert!(env.ctx.store.list().unwrap().is_empty());
    }

    #[test]
    fn a_missing_claude_app_fails_before_touching_the_store() {
        let env = Env::with_base(None);
        let err = create(&env.ctx, request("Work"), &mut |_| {}).unwrap_err();
        assert!(matches!(err, CliError::BaseMissing));
        assert!(env.ctx.store.list().unwrap().is_empty());
    }

    #[test]
    fn the_maximum_number_of_instances_is_enforced() {
        let env = Env::new();
        env.ctx
            .store
            .update_settings(|s| s.max_instances = 1)
            .unwrap();
        create(&env.ctx, request("One"), &mut |_| {}).unwrap();
        let err = create(&env.ctx, request("Two"), &mut |_| {}).unwrap_err();
        assert!(
            err.to_string().contains("maximum number of instances"),
            "{err}"
        );
        assert_eq!(env.ctx.store.list().unwrap().len(), 1);
    }

    #[test]
    fn an_existing_app_with_the_same_name_is_refused() {
        let env = Env::new();
        std::fs::create_dir_all(env.ctx.apps_dir.join("Work.app")).unwrap();
        let err = create(&env.ctx, request("Work"), &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains("already exists"), "{err}");
        assert!(env.ctx.store.list().unwrap().is_empty());
    }

    #[test]
    fn bad_names_badges_and_icons_are_rejected() {
        let env = Env::new();
        assert!(create(&env.ctx, request("Claude"), &mut |_| {}).is_err());
        let mut bad_badge = request("Work");
        bad_badge.icon.badge = Some("toolong".into());
        assert!(create(&env.ctx, bad_badge, &mut |_| {}).is_err());
        let mut missing_png = request("Work");
        missing_png.icon = IconSpec::custom(env.dir.path().join("nope.png"));
        assert!(create(&env.ctx, missing_png, &mut |_| {}).is_err());
        assert!(env.ctx.store.list().unwrap().is_empty());
    }

    #[test]
    fn a_custom_icon_is_copied_into_the_home_and_a_config_dir_is_stored() {
        let env = Env::new();
        let png = env.dir.path().join("pic.png");
        std::fs::write(&png, b"png").unwrap();
        let mut req = request("Work");
        req.icon = IconSpec::custom(&png);
        req.update_check = Some(false);
        let config_dir = env.dir.path().join("cfg");
        req.claude_config_dir = Some(config_dir.clone());
        req.launch = true;
        let outcome = create(&env.ctx, req, &mut |_| {}).unwrap();
        match &outcome.instance.icon.kind {
            doppel_core::IconKind::Custom { png_path } => {
                assert_eq!(png_path.parent().unwrap(), env.ctx.home_dir().join("icons"));
                assert!(png_path.is_file());
            }
            other => panic!("{other:?}"),
        }
        assert!(!outcome.instance.update_check);
        assert_eq!(
            outcome.instance.claude_config_dir.as_deref(),
            Some(config_dir.as_path())
        );
        assert!(outcome.launched);
        assert_eq!(env.events(), ["build Work", "launch Work"]);
    }

    #[test]
    fn a_failed_build_also_removes_the_copied_icon() {
        let env = Env::new();
        env.log.lock().unwrap().fail_builds = true;
        let png = env.dir.path().join("pic.png");
        std::fs::write(&png, b"png").unwrap();
        let mut req = request("Work");
        req.icon = IconSpec::custom(&png);
        assert!(create(&env.ctx, req, &mut |_| {}).is_err());
        let icons = env.ctx.home_dir().join("icons");
        let left = std::fs::read_dir(icons).map(|d| d.count()).unwrap_or(0);
        assert_eq!(left, 0);
    }
}
