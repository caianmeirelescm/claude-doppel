//! `doppel restore`, `doppel forget` and `doppel list --kept`: instances that were deleted while their login and
//! data were kept.
//!
//! Deleting with "keep the data" leaves the data directory on disk and records a *kept profile* in the store
//! (name, slug, bundle id, data directory, icon, options). Restoring registers the instance again with the same
//! slug, bundle id and data directory (the same bundle id keeps the macOS privacy permissions, the same data
//! directory keeps the login) and builds its app again. Nothing is moved or deleted by a restore, and a folder
//! that no record names is never adopted.

use std::path::PathBuf;

use chrono::SecondsFormat;
use doppel_core::{BuildStep, IconKind, IconSpec, Instance, KeptProfile, validate_name};
use serde::Serialize;

use crate::context::Context;
use crate::error::{CliError, Result};
use crate::icon;

use super::{Progress, build_instance};

/// One kept profile for display. The JSON form of this struct is the stable output of `doppel list --kept --json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeptEntry {
    /// Id the instance had (UUID).
    pub id: String,
    /// Display name the instance had.
    pub name: String,
    /// Slug the instance had.
    pub slug: String,
    /// Bundle identifier the instance had.
    pub bundle_id: String,
    /// The data directory that was kept.
    pub data_dir: PathBuf,
    /// Whether the data directory is still on disk (without it there is nothing to restore).
    pub data_exists: bool,
    /// Icon the instance had.
    pub icon: IconSpec,
    /// `CLAUDE_CONFIG_DIR` the instance had, if isolated.
    pub claude_config_dir: Option<PathBuf>,
    /// Whether the instance checked for updates on open.
    pub update_check: bool,
    /// When it was deleted, RFC 3339 in UTC.
    pub deleted_at: String,
}

impl KeptEntry {
    fn of(ctx: &Context, profile: &KeptProfile) -> Self {
        Self {
            id: profile.id.to_string(),
            name: profile.name.clone(),
            slug: profile.slug.clone(),
            bundle_id: profile.bundle_id.clone(),
            data_dir: profile.data_dir.clone(),
            data_exists: data_exists(ctx, profile),
            icon: profile.icon.clone(),
            claude_config_dir: profile.claude_config_dir.clone(),
            update_check: profile.update_check,
            deleted_at: profile
                .deleted_at
                .to_rfc3339_opts(SecondsFormat::Secs, true),
        }
    }
}

/// Whether the data directory of `profile` is on disk and usable: it must resolve to a folder. A dangling symlink
/// (the profile lived on a volume that is not mounted), a plain file or a missing path do not count, so a profile
/// is never "restored" without its data. The files may be where the system redirected them.
fn data_exists(ctx: &Context, profile: &KeptProfile) -> bool {
    ctx.platform().data_locations(&profile.data_dir).is_usable()
}

/// What [`restore`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreOutcome {
    /// The instance, registered again and rebuilt.
    pub instance: Instance,
    /// The record that was used (and removed).
    pub profile: KeptProfile,
    /// Non-fatal problems (the build warnings, or a custom icon that was gone).
    pub warnings: Vec<String>,
}

/// The kept profiles, oldest first.
pub fn kept(ctx: &Context) -> Result<Vec<KeptEntry>> {
    Ok(ctx
        .store
        .kept_profiles()?
        .iter()
        .map(|profile| KeptEntry::of(ctx, profile))
        .collect())
}

/// Registers the kept profile `key` (id, slug or name) as an instance again and builds its app in the apps folder.
///
/// `name` replaces the recorded name. The instance keeps its slug, bundle id and data directory. The same rules
/// as for a new instance apply (maximum number of instances, a valid and unique name, the app must not exist yet),
/// and the data directory must still exist. When anything fails, including the build, the store is as it was and
/// the profile stays, so it can be tried again. The data directory is never touched.
pub fn restore(
    ctx: &Context,
    key: &str,
    name: Option<&str>,
    progress: Progress<'_>,
) -> Result<RestoreOutcome> {
    ctx.require_base()?;
    let profile = ctx.store.find_kept(key)?;
    if !data_exists(ctx, &profile) {
        return Err(CliError::invalid(format!(
            "the data folder of {:?} is not available ({}): it is gone or on a volume that is not mounted, so there is nothing to restore yet. Mount it and try again, or run `doppel forget {}` to drop the record.",
            profile.name,
            profile.data_dir.display(),
            profile.id
        )));
    }
    let wanted = validate_name(name.unwrap_or(&profile.name)).map_err(doppel_core::Error::from)?;
    let target = ctx.app_path_for(&wanted);
    if target.symlink_metadata().is_ok() {
        return Err(CliError::invalid(format!(
            "{} already exists. Choose another name with --name.",
            target.display()
        )));
    }

    let app_path_for = |name: &str| ctx.app_path_for(name);
    let (instance, record) =
        ctx.store
            .restore_kept(&profile.id.to_string(), Some(&wanted), app_path_for)?;
    let result = finish(ctx, &instance, progress);
    match result {
        Ok((instance, warnings)) => Ok(RestoreOutcome {
            instance,
            profile: record,
            warnings,
        }),
        Err(error) => {
            // Undo: the instance must not stay in the store without an app, and the record must not be lost.
            let _ = ctx.store.abort_restore(instance.id, record);
            Err(error)
        }
    }
}

/// Falls back to the default icon when the custom image of the profile is gone, then builds.
fn finish(
    ctx: &Context,
    instance: &Instance,
    progress: Progress<'_>,
) -> Result<(Instance, Vec<String>)> {
    let mut instance = instance.clone();
    let mut notes = Vec::new();
    if let IconKind::Custom { png_path } = &instance.icon.kind {
        if !png_path.is_file() {
            notes.push(format!(
                "the custom icon image {} is gone; the default icon is used (change it with `doppel edit`)",
                png_path.display()
            ));
            let badge = instance.icon.badge.clone();
            instance = ctx.store.update(instance.id, |i| {
                i.icon = IconSpec {
                    badge,
                    ..IconSpec::default()
                };
                Ok(())
            })?;
        }
    }
    progress(BuildStep::Validate);
    let (built, mut warnings) = build_instance(ctx, ctx.platform(), &instance, progress)?;
    notes.append(&mut warnings);
    Ok((built, notes))
}

/// Drops the kept profile `key` (id, slug or name). Only the record goes: the data directory stays on disk and
/// nothing else is touched, except the copy of a custom icon image that Doppel made for the record.
pub fn forget(ctx: &Context, key: &str) -> Result<KeptProfile> {
    let profile = ctx.store.forget_kept(key)?;
    icon::discard_managed(&ctx.home_dir(), &profile.icon);
    Ok(profile)
}

#[cfg(test)]
mod tests {
    use super::super::create::{CreateRequest, create};
    use super::super::delete::delete;
    use super::super::testing::Env;
    use super::*;
    use std::fs;

    fn made(env: &Env, name: &str) -> Instance {
        let request = CreateRequest {
            name: name.to_owned(),
            icon: IconSpec::default(),
            update_check: Some(false),
            claude_config_dir: Some(std::env::temp_dir().join("doppel-test-cfg")),
            launch: false,
        };
        create(&env.ctx, request, &mut |_| {}).unwrap().instance
    }

    /// Creates an instance, gives it a data folder with a login file and deletes it keeping the data.
    fn made_and_deleted(env: &Env, name: &str) -> Instance {
        let instance = made(env, name);
        fs::create_dir_all(&instance.data_dir).unwrap();
        fs::write(instance.data_dir.join("session"), "token").unwrap();
        delete(&env.ctx, &instance.slug, true).unwrap();
        instance
    }

    #[test]
    fn recreating_a_deleted_instance_gets_a_new_slug_which_is_why_restore_exists() {
        let env = Env::new();
        let before = made_and_deleted(&env, "Work");
        let again = made(&env, "Work");
        assert_eq!(again.slug, "work-2");
        assert_ne!(again.data_dir, before.data_dir);
    }

    #[test]
    fn restore_registers_the_same_slug_bundle_id_and_data_dir_and_builds() {
        let env = Env::new();
        let before = made_and_deleted(&env, "Work");
        assert_eq!(env.ctx.store.kept_profiles().unwrap().len(), 1);

        let mut steps = Vec::new();
        let outcome = restore(&env.ctx, "work", None, &mut |s| steps.push(s)).unwrap();
        let instance = &outcome.instance;
        assert_eq!(instance.slug, before.slug);
        assert_eq!(instance.bundle_id, before.bundle_id);
        assert_eq!(instance.data_dir, before.data_dir);
        assert_eq!(instance.name, "Work");
        assert_eq!(instance.icon, before.icon);
        assert_eq!(instance.claude_config_dir, before.claude_config_dir);
        assert!(!instance.update_check);
        assert_eq!(instance.app_path, env.ctx.apps_dir.join("Work.app"));
        assert!(instance.app_path.is_dir(), "the app was built");
        assert!(instance.built_from_version.is_some());
        assert!(steps.contains(&BuildStep::Done));
        assert_eq!(outcome.warnings, ["fake warning"]);

        assert_eq!(env.ctx.store.list().unwrap(), vec![instance.clone()]);
        assert!(env.ctx.store.kept_profiles().unwrap().is_empty());
        assert_eq!(
            fs::read_to_string(before.data_dir.join("session")).unwrap(),
            "token",
            "the data is untouched"
        );
        assert_eq!(
            env.events(),
            ["build Work", "delete Work keep_data=true", "build Work"]
        );
    }

    #[test]
    fn restore_can_pick_a_new_name_and_keeps_the_identity() {
        let env = Env::new();
        let before = made_and_deleted(&env, "Work");
        made(&env, "Work"); // takes the name again (as work-2)
        let err = restore(&env.ctx, "work", None, &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains("already exists"), "{err}");
        assert_eq!(env.ctx.store.kept_profiles().unwrap().len(), 1, "kept");

        let outcome = restore(
            &env.ctx,
            &before.id.to_string(),
            Some("Work old"),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(outcome.instance.name, "Work old");
        assert_eq!(outcome.instance.slug, "work");
        assert_eq!(outcome.instance.data_dir, before.data_dir);
        assert_eq!(
            outcome.instance.app_path,
            env.ctx.apps_dir.join("Work old.app")
        );
    }

    #[test]
    fn restore_enforces_the_name_rules_and_the_maximum() {
        let env = Env::new();
        made_and_deleted(&env, "Work");
        let err = restore(&env.ctx, "work", Some("Claude"), &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains("Claude"), "{err}");
        let err = restore(&env.ctx, "work", Some("a/b"), &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains("must not contain"), "{err}");

        env.ctx
            .store
            .update_settings(|s| s.max_instances = 1)
            .unwrap();
        made(&env, "Other");
        let err = restore(&env.ctx, "work", None, &mut |_| {}).unwrap_err();
        assert!(
            err.to_string().contains("maximum number of instances"),
            "{err}"
        );
        assert_eq!(env.ctx.store.kept_profiles().unwrap().len(), 1);
        assert_eq!(env.ctx.store.list().unwrap().len(), 1);
    }

    #[test]
    fn a_failed_build_puts_everything_back() {
        let env = Env::new();
        made_and_deleted(&env, "Work");
        env.log.lock().unwrap().fail_builds = true;
        let err = restore(&env.ctx, "work", None, &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains("failed on purpose"), "{err}");
        assert!(env.ctx.store.list().unwrap().is_empty());
        let kept = env.ctx.store.kept_profiles().unwrap();
        assert_eq!(kept.len(), 1, "the profile is not lost");
        assert_eq!(kept[0].slug, "work");

        env.log.lock().unwrap().fail_builds = false;
        restore(&env.ctx, "work", None, &mut |_| {}).unwrap();
        assert_eq!(env.ctx.store.list().unwrap().len(), 1);
    }

    #[test]
    fn a_profile_kept_where_the_system_redirected_it_can_be_restored() {
        let env = Env::new();
        let instance = made(&env, "Work");
        let physical = env.dir.path().join("cache/Doppel-work");
        fs::create_dir_all(&physical).unwrap();
        fs::write(physical.join("session"), "login").unwrap();
        env.log.lock().unwrap().physical_data = Some(physical.clone());

        assert!(
            delete(&env.ctx, "work", true)
                .unwrap()
                .kept_profile
                .is_some()
        );
        assert!(!instance.data_dir.exists());
        assert!(kept(&env.ctx).unwrap()[0].data_exists);
        let restored = restore(&env.ctx, "work", None, &mut |_| {}).unwrap();
        assert_eq!(
            restored.instance.data_dir, instance.data_dir,
            "the recorded path"
        );
        assert!(physical.join("session").is_file());
    }

    #[test]
    fn a_missing_data_folder_cannot_be_restored_only_forgotten() {
        let env = Env::new();
        let before = made_and_deleted(&env, "Work");
        fs::remove_dir_all(&before.data_dir).unwrap();

        let entries = kept(&env.ctx).unwrap();
        assert_eq!(entries.len(), 1);
        assert!(!entries[0].data_exists);

        let err = restore(&env.ctx, "work", None, &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains("data folder"), "{err}");
        assert!(
            err.to_string()
                .contains(&format!("doppel forget {}", before.id)),
            "{err}"
        );
        assert!(env.ctx.store.list().unwrap().is_empty());
        assert_eq!(env.ctx.store.kept_profiles().unwrap().len(), 1);

        forget(&env.ctx, "work").unwrap();
        assert!(env.ctx.store.kept_profiles().unwrap().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_link_or_a_plain_file_is_not_a_data_folder() {
        for broken in ["dangling link", "plain file"] {
            let env = Env::new();
            let before = made_and_deleted(&env, "Work");
            // The profile lived on a volume that is not mounted: its path is a link into nowhere (or a stub).
            let moved = env.dir.path().join("volume-data");
            fs::rename(&before.data_dir, &moved).unwrap();
            if broken == "dangling link" {
                std::os::unix::fs::symlink(env.dir.path().join("Volumes/gone"), &before.data_dir)
                    .unwrap();
            } else {
                fs::write(&before.data_dir, "stub").unwrap();
            }

            assert!(!kept(&env.ctx).unwrap()[0].data_exists, "{broken}");
            let err = restore(&env.ctx, "work", None, &mut |_| {}).unwrap_err();
            assert!(err.to_string().contains("not available"), "{broken}: {err}");
            assert!(
                err.to_string().contains("unmounted") || err.to_string().contains("not mounted")
            );
            assert!(env.ctx.store.list().unwrap().is_empty(), "{broken}");
            assert_eq!(env.ctx.store.kept_profiles().unwrap().len(), 1, "{broken}");
            assert_eq!(env.events(), ["build Work", "delete Work keep_data=true"]);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_real_folder_is_a_data_folder() {
        let env = Env::new();
        let before = made_and_deleted(&env, "Work");
        let moved = env.dir.path().join("volume-data");
        fs::rename(&before.data_dir, &moved).unwrap();
        std::os::unix::fs::symlink(&moved, &before.data_dir).unwrap();
        assert!(kept(&env.ctx).unwrap()[0].data_exists);
        restore(&env.ctx, "work", None, &mut |_| {}).unwrap();
    }

    #[test]
    fn two_deleted_instances_with_one_slug_are_told_apart_by_their_ids() {
        let env = Env::new();
        let one = made_and_deleted(&env, "One");
        let two = made_and_deleted(&env, "Two");
        // An older store can hold two records that share a slug.
        let path = env.ctx.store.path().to_path_buf();
        let mut json: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        json["kept_profiles"][1]["slug"] = one.slug.clone().into();
        fs::write(&path, serde_json::to_vec_pretty(&json).unwrap()).unwrap();

        let err = restore(&env.ctx, &one.slug, None, &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains("more than one"), "{err}");
        assert!(err.to_string().contains(&one.id.to_string()), "{err}");
        assert!(err.to_string().contains(&two.id.to_string()), "{err}");
        assert!(forget(&env.ctx, &one.slug).is_err());
        assert_eq!(env.ctx.store.kept_profiles().unwrap().len(), 2);

        let entries = kept(&env.ctx).unwrap();
        assert_eq!(entries[0].id, one.id.to_string());
        assert!(
            crate::render::kept(&entries).contains(&two.id.to_string()),
            "the table shows the ids"
        );

        let restored = restore(&env.ctx, &two.id.to_string(), None, &mut |_| {}).unwrap();
        assert_eq!(restored.instance.id, two.id);
        assert_eq!(restored.instance.data_dir, two.data_dir);
        forget(&env.ctx, &one.id.to_string()).unwrap();
        assert!(env.ctx.store.kept_profiles().unwrap().is_empty());
    }

    #[test]
    fn restore_needs_the_claude_app_and_a_known_profile() {
        let env = Env::new();
        made_and_deleted(&env, "Work");
        let err = restore(&env.ctx, "nope", None, &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains("no instance matches"), "{err}");

        let none = Env::with_base(None);
        let err = restore(&none.ctx, "work", None, &mut |_| {}).unwrap_err();
        assert!(matches!(err, CliError::BaseMissing), "{err}");
    }

    #[test]
    fn restore_refuses_when_the_app_file_is_taken() {
        let env = Env::new();
        made_and_deleted(&env, "Work");
        fs::create_dir_all(env.ctx.apps_dir.join("Work.app")).unwrap();
        let err = restore(&env.ctx, "work", None, &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains("already exists"), "{err}");
        assert_eq!(env.ctx.store.kept_profiles().unwrap().len(), 1);
        assert!(env.ctx.store.list().unwrap().is_empty());
    }

    #[test]
    fn deleting_the_data_leaves_no_profile_and_a_never_started_instance_neither() {
        let env = Env::new();
        let first = made(&env, "Work");
        fs::create_dir_all(&first.data_dir).unwrap();
        let outcome = delete(&env.ctx, "work", false).unwrap();
        assert!(outcome.kept_profile.is_none());
        assert!(env.ctx.store.kept_profiles().unwrap().is_empty());

        // Keeping data that was never created: there is nothing to restore, so nothing is recorded.
        let second = made(&env, "Play");
        assert!(!second.data_dir.exists());
        let outcome = delete(&env.ctx, "play", true).unwrap();
        assert!(outcome.data_kept);
        assert!(outcome.kept_profile.is_none());
        assert!(env.ctx.store.kept_profiles().unwrap().is_empty());
    }

    #[test]
    fn forget_drops_only_the_record() {
        let env = Env::new();
        let before = made_and_deleted(&env, "Work");
        made_and_deleted(&env, "Play");
        let dropped = forget(&env.ctx, "work").unwrap();
        assert_eq!(dropped.slug, "work");
        let left = env.ctx.store.kept_profiles().unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].slug, "play");
        assert!(before.data_dir.join("session").is_file(), "files stay");
        assert!(forget(&env.ctx, "work").is_err());
    }

    #[test]
    fn a_custom_icon_survives_the_delete_and_a_missing_one_falls_back() {
        let env = Env::new();
        let png = env.dir.path().join("pic.png");
        fs::write(&png, b"png").unwrap();
        let request = CreateRequest {
            name: "Work".into(),
            icon: IconSpec::custom(&png).with_badge("W"),
            update_check: None,
            claude_config_dir: None,
            launch: false,
        };
        let instance = create(&env.ctx, request, &mut |_| {}).unwrap().instance;
        let IconKind::Custom { png_path } = instance.icon.kind.clone() else {
            panic!("custom icon expected")
        };
        fs::create_dir_all(&instance.data_dir).unwrap();
        delete(&env.ctx, "work", true).unwrap();
        assert!(png_path.is_file(), "the record still needs the image");

        let restored = restore(&env.ctx, "work", None, &mut |_| {}).unwrap();
        assert_eq!(restored.instance.icon.kind, instance.icon.kind);

        // Gone image: default icon, same badge, and a note.
        delete(&env.ctx, "work", true).unwrap();
        fs::remove_file(&png_path).unwrap();
        let restored = restore(&env.ctx, "work", None, &mut |_| {}).unwrap();
        assert_eq!(restored.instance.icon.badge.as_deref(), Some("W"));
        assert!(matches!(
            restored.instance.icon.kind,
            IconKind::Preset { .. }
        ));
        assert!(
            restored.warnings.iter().any(|w| w.contains("icon")),
            "{:?}",
            restored.warnings
        );
    }

    #[test]
    fn forgetting_a_profile_removes_its_managed_icon_copy() {
        let env = Env::new();
        let png = env.dir.path().join("pic.png");
        fs::write(&png, b"png").unwrap();
        let request = CreateRequest {
            name: "Work".into(),
            icon: IconSpec::custom(&png),
            update_check: None,
            claude_config_dir: None,
            launch: false,
        };
        let instance = create(&env.ctx, request, &mut |_| {}).unwrap().instance;
        let IconKind::Custom { png_path } = instance.icon.kind.clone() else {
            panic!("custom icon expected")
        };
        fs::create_dir_all(&instance.data_dir).unwrap();
        delete(&env.ctx, "work", true).unwrap();
        forget(&env.ctx, "work").unwrap();
        assert!(!png_path.exists());
        assert!(png.exists(), "the user's file is never touched");
    }

    #[test]
    fn kept_entries_describe_the_profile() {
        let env = Env::new();
        let before = made_and_deleted(&env, "Work");
        let entries = kept(&env.ctx).unwrap();
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert_eq!(entry.id, before.id.to_string());
        assert_eq!(entry.name, "Work");
        assert_eq!(entry.slug, "work");
        assert_eq!(entry.bundle_id, before.bundle_id);
        assert_eq!(entry.data_dir, before.data_dir);
        assert!(entry.data_exists);
        assert!(entry.deleted_at.ends_with('Z'), "{}", entry.deleted_at);
        let json = serde_json::to_value(entry).unwrap();
        assert_eq!(json["slug"], "work");
        assert_eq!(json["data_exists"], true);
    }
}
