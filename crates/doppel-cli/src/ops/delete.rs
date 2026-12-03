//! `doppel delete`: remove an instance, its app and (unless kept) its data.

use doppel_core::{Instance, KeptProfile, paths};

use crate::context::Context;
use crate::error::{CliError, Result};
use crate::icon;

/// What [`delete`] removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteOutcome {
    /// The instance that was deleted.
    pub instance: Instance,
    /// Whether the data directory was kept.
    pub data_kept: bool,
    /// The record that lets the instance be restored with `doppel restore`: set when the data directory was kept
    /// and exists (an instance that never started has no data to keep).
    pub kept_profile: Option<KeptProfile>,
    /// Non-fatal problems: an app at the registered path that is not this instance's (it was left in place).
    pub warnings: Vec<String>,
}

/// Deletes the instance identified by `key` (id, slug or name).
///
/// The app (and the data directory unless `keep_data`) goes to the Trash through the platform backend; an app at
/// the registered path that is not this instance's own is left alone and reported in `warnings`. The
/// store entry is removed only after that succeeded, so a refusal (for example because the instance is
/// running) leaves everything as it was. When the data is kept, the instance is recorded as a kept profile in the
/// same store write, so it can be restored later with the same slug, bundle id and data directory.
///
/// Everything happens under the instance's lock ([`doppel_core::Platform::lock_instance`]): while a build of it is running in
/// another process, the delete fails fast ("already being built") instead of trashing what that build is
/// assembling and leaving it to install an app that has no store entry.
pub fn delete(ctx: &Context, key: &str, keep_data: bool) -> Result<DeleteOutcome> {
    let instance = ctx.store.find(key)?;
    let _lock = ctx.platform().lock_instance(&instance)?;
    // What a build that just finished recorded (its app path) is what must be removed.
    let instance = ctx.store.find(&instance.id.to_string())?;
    if !keep_data {
        refuse_to_trash_another_profile(ctx, &instance)?;
    }
    let warnings = ctx.platform().delete(&instance, keep_data)?;
    let kept_profile = if keep_data && ctx.platform().data_locations(&instance.data_dir).exists() {
        Some(ctx.store.remove_keeping_profile(instance.id)?.1)
    } else {
        ctx.store.remove(instance.id)?;
        None
    };
    // A kept profile still needs its icon image to be restored.
    if kept_profile.is_none() {
        icon::discard_managed(&ctx.home_dir(), &instance.icon);
    }
    Ok(DeleteOutcome {
        instance,
        data_kept: keep_data,
        kept_profile,
        warnings,
    })
}

/// Deleting the data of `instance` must not take another profile along: a registered instance or a kept profile
/// whose folder is inside this one (or the same). Registration refuses such folders, but a store written by an
/// older version can hold them.
fn refuse_to_trash_another_profile(ctx: &Context, instance: &Instance) -> Result<()> {
    let others = ctx
        .store
        .list()?
        .into_iter()
        .filter(|other| other.id != instance.id)
        .map(|other| (other.name, other.data_dir))
        .chain(
            ctx.store
                .kept_profiles()?
                .into_iter()
                .map(|kept| (format!("{} (deleted, data kept)", kept.name), kept.data_dir)),
        );
    for (name, data_dir) in others {
        if paths::overlaps(&instance.data_dir, &data_dir) {
            return Err(CliError::invalid(format!(
                "the data folder of {:?} ({}) overlaps the one of {name:?} ({}); deleting it would take that profile along. Nothing was deleted; delete with --keep-data, or move one of the folders first",
                instance.name,
                instance.data_dir.display(),
                data_dir.display()
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::create::{CreateRequest, create};
    use super::super::testing::Env;
    use super::*;
    use doppel_core::IconSpec;

    fn made(env: &Env, name: &str) {
        create(
            &env.ctx,
            CreateRequest {
                name: name.to_owned(),
                icon: IconSpec::default(),
                update_check: None,
                claude_config_dir: None,
                launch: false,
            },
            &mut |_| {},
        )
        .unwrap();
    }

    #[test]
    fn delete_removes_the_app_and_the_store_entry() {
        let env = Env::new();
        made(&env, "Work");
        let outcome = delete(&env.ctx, "work", false).unwrap();
        assert!(!outcome.data_kept);
        assert!(env.ctx.store.list().unwrap().is_empty());
        assert!(!env.ctx.apps_dir.join("Work.app").exists());
        assert_eq!(env.events().last().unwrap(), "delete Work keep_data=false");
    }

    #[test]
    fn keep_data_is_passed_to_the_backend() {
        let env = Env::new();
        made(&env, "Work");
        let outcome = delete(&env.ctx, "Work", true).unwrap();
        assert!(outcome.data_kept);
        assert_eq!(env.events().last().unwrap(), "delete Work keep_data=true");
    }

    #[test]
    fn delete_fails_fast_while_the_instance_is_being_built() {
        let env = Env::new();
        made(&env, "Work");
        let work = env.ctx.store.find("work").unwrap();
        // Another process is building it (it holds the instance lock).
        let building = env.ctx.platform().lock_instance(&work).unwrap();

        let err = delete(&env.ctx, "work", false).unwrap_err().to_string();
        assert!(err.contains("already being built"), "{err}");
        assert_eq!(env.ctx.store.list().unwrap().len(), 1, "still registered");
        assert!(work.app_path.exists(), "the app is untouched");
        assert!(
            !env.events().iter().any(|e| e.starts_with("delete")),
            "{:?}",
            env.events()
        );

        // Once the build is over the delete goes through.
        drop(building);
        delete(&env.ctx, "work", false).unwrap();
        assert!(env.ctx.store.list().unwrap().is_empty());
    }

    #[test]
    fn the_app_and_the_store_entry_are_removed_under_the_lock() {
        let env = Env::new();
        made(&env, "Work");
        env.log.lock().unwrap().lock_events.clear();
        delete(&env.ctx, "work", false).unwrap();
        // Released only after the store entry was gone.
        assert_eq!(
            env.log.lock().unwrap().lock_events,
            ["lock Work", "unlock Work in_store=false"]
        );
    }

    #[test]
    fn a_foreign_app_at_the_registered_path_is_reported_and_the_entry_still_goes() {
        let env = Env::new();
        made(&env, "Work");
        env.log.lock().unwrap().delete_warnings = vec!["Work.app was left in place".to_owned()];
        let outcome = delete(&env.ctx, "work", false).unwrap();
        assert_eq!(outcome.warnings, ["Work.app was left in place"]);
        assert!(env.ctx.store.list().unwrap().is_empty());
    }

    #[test]
    fn deleting_the_data_never_takes_another_profile_along() {
        let env = Env::new();
        made(&env, "Work");
        made(&env, "Play");
        let work = env.ctx.store.find("work").unwrap();
        let play = env.ctx.store.find("play").unwrap();
        // An older store can hold a profile inside another one's folder.
        let inner = work.data_dir.join("Claude-play");
        std::fs::create_dir_all(&inner).unwrap();
        let path = env.ctx.store.path().to_path_buf();
        let mut json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        json["instances"][1]["data_dir"] = inner.to_string_lossy().into_owned().into();
        std::fs::write(&path, serde_json::to_vec_pretty(&json).unwrap()).unwrap();

        let err = delete(&env.ctx, "work", false).unwrap_err().to_string();
        assert!(err.contains("overlaps"), "{err}");
        assert!(err.contains("Play"), "{err}");
        assert_eq!(env.ctx.store.list().unwrap().len(), 2, "nothing changed");
        assert!(work.app_path.exists(), "the app is untouched");
        assert!(inner.is_dir());
        assert!(!env.events().iter().any(|e| e.starts_with("delete")));

        // The inner one is refused too (its folder is part of the other profile), and so is deleting the outer
        // one's data while the inner profile is only kept. Keeping the data trashes none of it.
        assert!(delete(&env.ctx, &play.id.to_string(), false).is_err());
        delete(&env.ctx, "work", true).unwrap();
        assert!(delete(&env.ctx, &play.id.to_string(), false).is_err());
        delete(&env.ctx, &play.id.to_string(), true).unwrap();
        assert!(inner.is_dir());
    }

    #[test]
    fn unknown_instances_are_an_error() {
        let env = Env::new();
        assert!(delete(&env.ctx, "nope", false).is_err());
    }
}
