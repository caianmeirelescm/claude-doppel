//! `doppel delete`: remove an instance, its app and (unless kept) its data.

use doppel_core::{Instance, KeptProfile};

use crate::context::Context;
use crate::error::Result;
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
}

/// Deletes the instance identified by `key` (id, slug or name).
///
/// The app (and the data directory unless `keep_data`) goes to the Trash through the platform backend. The
/// store entry is removed only after that succeeded, so a refusal (for example because the instance is
/// running) leaves everything as it was. When the data is kept, the instance is recorded as a kept profile in the
/// same store write, so it can be restored later with the same slug, bundle id and data directory.
pub fn delete(ctx: &Context, key: &str, keep_data: bool) -> Result<DeleteOutcome> {
    let instance = ctx.store.find(key)?;
    ctx.platform().delete(&instance, keep_data)?;
    let kept_profile = if keep_data && instance.data_dir.symlink_metadata().is_ok() {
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
    })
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
    fn unknown_instances_are_an_error() {
        let env = Env::new();
        assert!(delete(&env.ctx, "nope", false).is_err());
    }
}
