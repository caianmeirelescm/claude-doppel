//! `doppel edit`: change an instance, rebuilding it only when something inside the app changed.
//!
//! The name, the icon and the Claude config directory are written into the app bundle (the launcher keeps the
//! folder in its `Info.plist` as a fallback for when the store cannot be read, so it must always match the
//! store), so changing any of them rebuilds. The update-check toggle only lives in the store (the launcher reads
//! it at every start), so changing it only updates the store. A rename builds the app under the new name first
//! and moves the old app to the Trash only after the new one is verified; slug, bundle id and data directory
//! never change, so the login and the privacy permissions survive.

use std::path::{Path, PathBuf};

use doppel_core::{Error, IconKind, Instance, validate_name};

use crate::context::Context;
use crate::error::{CliError, Result};
use crate::icon::{self, IconChoice};

use super::{Progress, build_instance, expand_path};

/// What to do with the badge of the icon.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum BadgeChange {
    /// Leave it as it is.
    #[default]
    Keep,
    /// Set it (one or two letters or digits).
    Set(String),
    /// Remove it.
    Clear,
}

/// What to do with the Claude config directory.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ConfigDirChange {
    /// Leave it as it is.
    #[default]
    Keep,
    /// Isolate Claude Code and Cowork in this directory.
    Set(PathBuf),
    /// Go back to the shared `~/.claude`.
    Clear,
}

/// The changes to apply; every field that is empty leaves its setting alone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EditRequest {
    /// New display name.
    pub name: Option<String>,
    /// New icon body (the badge is kept unless [`EditRequest::badge`] says otherwise).
    pub icon: Option<IconChoice>,
    /// Badge change.
    pub badge: BadgeChange,
    /// New value of "check for updates on open".
    pub update_check: Option<bool>,
    /// Config directory change.
    pub claude_config_dir: ConfigDirChange,
}

/// What [`edit`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditOutcome {
    /// The instance after the change.
    pub instance: Instance,
    /// The instance before the change.
    pub previous: Instance,
    /// Whether the app was rebuilt.
    pub rebuilt: bool,
    /// Non-fatal problems (the build warnings, or an old app that could not be moved to the Trash).
    pub warnings: Vec<String>,
}

/// Applies `request` to the instance identified by `key` (id, slug or name).
pub fn edit(
    ctx: &Context,
    key: &str,
    request: EditRequest,
    progress: Progress<'_>,
) -> Result<EditOutcome> {
    let old = ctx.store.find(key)?;
    let home = ctx.home_dir();
    // Build where the app already lives: a rename keeps the folder, and an instance adopted in
    // `~/Applications` does not get a second copy in the default apps folder.
    let platform = ctx.platform_for_instance(&old)?;

    let new_name = request
        .name
        .as_deref()
        .map(|n| validate_name(n).map_err(Error::from))
        .transpose()?;
    let mut new_icon = old.icon.clone();
    if let Some(choice) = &request.icon {
        new_icon = icon::spec_from(choice, old.icon.badge.clone());
    }
    match &request.badge {
        BadgeChange::Keep => {}
        BadgeChange::Set(text) => new_icon.badge = Some(icon::validate_badge(text)?),
        BadgeChange::Clear => new_icon.badge = None,
    }
    let new_config_dir = match &request.claude_config_dir {
        ConfigDirChange::Keep => old.claude_config_dir.clone(),
        ConfigDirChange::Set(dir) => Some(expand_path(dir)?),
        ConfigDirChange::Clear => None,
    };

    let name_changed = new_name.as_ref().is_some_and(|n| *n != old.name);
    let icon_changed = request.icon.is_some() || new_icon != old.icon;
    let config_dir_changed = new_config_dir != old.claude_config_dir;
    let update_check = request.update_check.unwrap_or(old.update_check);
    let store_only_changed = update_check != old.update_check;
    if !name_changed && !icon_changed && !config_dir_changed && !store_only_changed {
        return Err(CliError::invalid("nothing to change"));
    }
    let rebuild = name_changed || icon_changed || config_dir_changed;
    if rebuild {
        ctx.require_base()?;
    }

    // Keep a private copy of a new custom image, so later rebuilds do not depend on the original file.
    let mut copied: Option<PathBuf> = None;
    if let Some(IconChoice::Image(source)) = &request.icon {
        let stored = icon::persist_custom(&home, &old.slug, source)?;
        new_icon.kind = IconKind::Custom {
            png_path: stored.clone(),
        };
        copied = Some(stored);
    }

    let apply = |target: &Instance, name: Option<&str>| {
        let target = target.clone();
        let name = name.map(str::to_owned);
        ctx.store.update(old.id, move |i| {
            if let Some(name) = name {
                i.name = name;
            }
            i.icon = target.icon;
            i.update_check = target.update_check;
            i.claude_config_dir = target.claude_config_dir;
            Ok(())
        })
    };
    let wanted = Instance {
        icon: new_icon,
        update_check,
        claude_config_dir: new_config_dir,
        ..old.clone()
    };
    let updated = match apply(&wanted, new_name.as_deref().filter(|_| name_changed)) {
        Ok(updated) => updated,
        Err(error) => {
            discard(&home, copied.as_deref());
            return Err(error.into());
        }
    };
    if !rebuild {
        return Ok(EditOutcome {
            instance: updated,
            previous: old,
            rebuilt: false,
            warnings: Vec::new(),
        });
    }

    match build_instance(ctx, platform.as_ref(), &updated, progress) {
        Ok((built, mut warnings)) => {
            if !same_app(&old.app_path, &built.app_path) {
                // The old app moves to the Trash only now that the new one is in place and verified.
                // Only if it is still this instance's own app: the platform leaves anything else at that path alone.
                match platform.delete(&old, true) {
                    Ok(mut notes) => warnings.append(&mut notes),
                    Err(e) => warnings.push(format!(
                        "the new app is ready, but the old one at {} could not be moved to the Trash: {e}",
                        old.app_path.display()
                    )),
                }
            }
            // The old managed image goes away only when the new icon no longer points at that same file (a
            // badge-only edit keeps the image, and later rebuilds still need it).
            if !same_custom_image(&built.icon, &old.icon) {
                icon::discard_managed(&home, &old.icon);
            }
            Ok(EditOutcome {
                instance: built,
                previous: old,
                rebuilt: true,
                warnings,
            })
        }
        Err(error) => {
            // Restore the previous settings: the old app is untouched, so the store must match it again.
            let _ = apply(&old, Some(&old.name));
            discard(&home, copied.as_deref());
            Err(error)
        }
    }
}

/// Whether both icons use the same custom image file.
fn same_custom_image(a: &doppel_core::IconSpec, b: &doppel_core::IconSpec) -> bool {
    matches!(
        (&a.kind, &b.kind),
        (IconKind::Custom { png_path: x }, IconKind::Custom { png_path: y }) if x == y
    )
}

fn discard(home: &Path, copied: Option<&Path>) {
    if let Some(path) = copied {
        icon::discard_managed(home, &doppel_core::IconSpec::custom(path));
    }
}

/// Whether two paths are the same folder on disk (they can differ only by case on a case-insensitive volume).
#[must_use]
pub fn same_app(a: &Path, b: &Path) -> bool {
    a == b || same_file(a, b)
}

/// Whether two existing paths point at the same file (same device and inode).
#[cfg(unix)]
fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
}

/// Without inodes, only equal paths count as the same app.
#[cfg(not(unix))]
fn same_file(_a: &Path, _b: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::super::create::{CreateRequest, create};
    use super::super::testing::Env;
    use super::*;
    use doppel_core::IconSpec;
    use std::fs;

    fn made(env: &Env, name: &str) -> Instance {
        let req = CreateRequest {
            name: name.to_owned(),
            icon: IconSpec::default(),
            update_check: None,
            claude_config_dir: None,
            launch: false,
        };
        create(&env.ctx, req, &mut |_| {}).unwrap().instance
    }

    #[test]
    fn a_rename_builds_at_the_new_path_and_then_removes_the_old_app() {
        let env = Env::new();
        let before = made(&env, "Work");
        let outcome = edit(
            &env.ctx,
            "work",
            EditRequest {
                name: Some("Office".into()),
                ..EditRequest::default()
            },
            &mut |_| {},
        )
        .unwrap();
        assert!(outcome.rebuilt);
        assert_eq!(outcome.instance.name, "Office");
        assert_eq!(
            outcome.instance.app_path,
            env.ctx.apps_dir.join("Office.app")
        );
        // Identity never changes on a rename.
        assert_eq!(outcome.instance.slug, before.slug);
        assert_eq!(outcome.instance.bundle_id, before.bundle_id);
        assert_eq!(outcome.instance.data_dir, before.data_dir);
        assert_eq!(outcome.instance.id, before.id);
        assert!(env.ctx.apps_dir.join("Office.app").is_dir());
        assert!(!env.ctx.apps_dir.join("Work.app").exists());
        let events = env.events();
        assert_eq!(
            events[1..],
            ["build Office", "delete Work keep_data=true"],
            "build first, trash the old app after: {events:?}"
        );
        assert_eq!(env.ctx.store.find("Office").unwrap().name, "Office");
    }

    #[test]
    fn toggling_update_check_does_not_rebuild() {
        let env = Env::new();
        made(&env, "Work");
        let outcome = edit(
            &env.ctx,
            "Work",
            EditRequest {
                update_check: Some(false),
                ..EditRequest::default()
            },
            &mut |_| panic!("no build expected"),
        )
        .unwrap();
        assert!(!outcome.rebuilt);
        assert!(!outcome.instance.update_check);
        assert_eq!(env.events(), ["build Work"], "only the creation built");
        assert!(!env.ctx.store.find("work").unwrap().update_check);
    }

    #[test]
    fn changing_the_config_dir_rebuilds_so_the_plist_matches_the_store() {
        // Absolute on every platform (a bare `/cfg/work` gets a drive prefix on Windows).
        let config_dir = std::env::temp_dir().join("doppel-test-cfg-work");
        let env = Env::new();
        made(&env, "Work");
        let mut steps = 0;
        let outcome = edit(
            &env.ctx,
            "Work",
            EditRequest {
                claude_config_dir: ConfigDirChange::Set(config_dir.clone()),
                ..EditRequest::default()
            },
            &mut |_| steps += 1,
        )
        .unwrap();
        assert!(outcome.rebuilt, "the folder is also written into the app");
        assert!(steps > 0, "progress is reported");
        assert_eq!(
            outcome.instance.claude_config_dir.as_deref(),
            Some(config_dir.as_path())
        );
        assert_eq!(
            env.events(),
            ["build Work", "build Work"],
            "rebuilt in place, no second app to trash"
        );

        let cleared = edit(
            &env.ctx,
            "work",
            EditRequest {
                claude_config_dir: ConfigDirChange::Clear,
                ..EditRequest::default()
            },
            &mut |_| {},
        )
        .unwrap();
        assert!(cleared.rebuilt);
        assert_eq!(cleared.instance.claude_config_dir, None);
        assert_eq!(env.events().len(), 3);

        // Setting the folder it already has is not a change.
        let same = edit(
            &env.ctx,
            "work",
            EditRequest {
                claude_config_dir: ConfigDirChange::Clear,
                ..EditRequest::default()
            },
            &mut |_| panic!("no build expected"),
        )
        .unwrap_err();
        assert!(same.to_string().contains("nothing to change"), "{same}");
    }

    #[test]
    fn a_failed_config_dir_rebuild_restores_the_store() {
        let config_dir = std::env::temp_dir().join("doppel-test-cfg-work");
        let env = Env::new();
        let before = made(&env, "Work");
        env.log.lock().unwrap().fail_builds = true;
        let err = edit(
            &env.ctx,
            "Work",
            EditRequest {
                claude_config_dir: ConfigDirChange::Set(config_dir),
                ..EditRequest::default()
            },
            &mut |_| {},
        )
        .unwrap_err();
        assert!(err.to_string().contains("failed on purpose"), "{err}");
        assert_eq!(env.ctx.store.find("work").unwrap(), before);
    }

    #[test]
    fn changing_the_config_dir_needs_the_claude_app_like_any_rebuild() {
        let env = Env::with_base(None);
        // Register without building: the base app is missing.
        env.ctx
            .store
            .add(doppel_core::NewInstance {
                name: "Work".into(),
                icon: IconSpec::default(),
                update_check: None,
                claude_config_dir: None,
                placement: doppel_core::Placement::Derived {
                    app_path: env.ctx.apps_dir.join("Work.app"),
                    data_root: env.ctx.data_root.clone(),
                },
            })
            .unwrap();
        let err = edit(
            &env.ctx,
            "Work",
            EditRequest {
                claude_config_dir: ConfigDirChange::Set(
                    std::env::temp_dir().join("doppel-test-cfg-work"),
                ),
                ..EditRequest::default()
            },
            &mut |_| {},
        )
        .unwrap_err();
        assert!(matches!(err, CliError::BaseMissing), "{err}");
        assert_eq!(
            env.ctx.store.find("work").unwrap().claude_config_dir,
            None,
            "nothing was saved"
        );
    }

    #[test]
    fn changing_the_icon_or_the_badge_rebuilds_in_place() {
        let env = Env::new();
        made(&env, "Work");
        let colors = icon::preset_colors("blue-white").unwrap();
        let outcome = edit(
            &env.ctx,
            "Work",
            EditRequest {
                icon: Some(IconChoice::Colors(colors)),
                badge: BadgeChange::Set("W".into()),
                ..EditRequest::default()
            },
            &mut |_| {},
        )
        .unwrap();
        assert!(outcome.rebuilt);
        assert_eq!(outcome.instance.icon.badge.as_deref(), Some("W"));
        assert_eq!(outcome.instance.app_path, outcome.previous.app_path);
        assert_eq!(
            env.events(),
            ["build Work", "build Work"],
            "no delete: same app"
        );

        let cleared = edit(
            &env.ctx,
            "Work",
            EditRequest {
                badge: BadgeChange::Clear,
                ..EditRequest::default()
            },
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(cleared.instance.icon.badge, None);
        // The colors stayed.
        assert_eq!(cleared.instance.icon.kind, outcome.instance.icon.kind);
    }

    #[test]
    fn a_failed_rebuild_restores_the_store() {
        let env = Env::new();
        let before = made(&env, "Work");
        env.log.lock().unwrap().fail_builds = true;
        let err = edit(
            &env.ctx,
            "Work",
            EditRequest {
                name: Some("Office".into()),
                badge: BadgeChange::Set("O".into()),
                update_check: Some(false),
                ..EditRequest::default()
            },
            &mut |_| {},
        )
        .unwrap_err();
        assert!(err.to_string().contains("failed on purpose"), "{err}");
        let stored = env.ctx.store.find("work").unwrap();
        assert_eq!(stored, before);
        assert!(env.ctx.apps_dir.join("Work.app").is_dir());
    }

    #[test]
    fn invalid_requests_are_rejected_without_changes() {
        let env = Env::new();
        let before = made(&env, "Work");
        made(&env, "Other");
        let attempt = |request: EditRequest| edit(&env.ctx, "work", request, &mut |_| {});
        assert!(
            attempt(EditRequest::default())
                .unwrap_err()
                .to_string()
                .contains("nothing to change")
        );
        assert!(
            attempt(EditRequest {
                name: Some("Claude".into()),
                ..Default::default()
            })
            .is_err()
        );
        assert!(
            attempt(EditRequest {
                name: Some("other".into()),
                ..Default::default()
            })
            .is_err()
        );
        assert!(
            attempt(EditRequest {
                badge: BadgeChange::Set("toolong".into()),
                ..Default::default()
            })
            .is_err()
        );
        assert!(
            attempt(EditRequest {
                icon: Some(IconChoice::Image(env.dir.path().join("missing.png"))),
                ..Default::default()
            })
            .is_err()
        );
        assert_eq!(env.ctx.store.find("work").unwrap(), before);
        assert!(
            edit(
                &env.ctx,
                "nope",
                EditRequest {
                    update_check: Some(true),
                    ..Default::default()
                },
                &mut |_| {}
            )
            .is_err()
        );
    }

    #[test]
    fn a_custom_image_is_copied_and_the_previous_copy_is_discarded() {
        let env = Env::new();
        made(&env, "Work");
        let png = env.dir.path().join("pic.png");
        fs::write(&png, b"1").unwrap();
        let first = edit(
            &env.ctx,
            "Work",
            EditRequest {
                icon: Some(IconChoice::Image(png.clone())),
                ..Default::default()
            },
            &mut |_| {},
        )
        .unwrap();
        let IconKind::Custom {
            png_path: first_copy,
        } = first.instance.icon.kind.clone()
        else {
            panic!("custom icon expected")
        };
        assert!(first_copy.is_file());
        std::thread::sleep(std::time::Duration::from_millis(5));
        let second = edit(
            &env.ctx,
            "Work",
            EditRequest {
                icon: Some(IconChoice::Colors(
                    icon::preset_colors("teal-white").unwrap(),
                )),
                ..Default::default()
            },
            &mut |_| {},
        )
        .unwrap();
        assert!(matches!(second.instance.icon.kind, IconKind::Preset { .. }));
        assert!(!first_copy.exists(), "the old copy is cleaned up");
        assert!(png.exists(), "the user's file is never touched");
    }

    #[test]
    fn a_rename_reports_when_the_old_app_was_not_the_instances_own_and_was_left_in_place() {
        let env = Env::new();
        made(&env, "Work");
        env.log.lock().unwrap().delete_warnings = vec!["Work.app was left in place".to_owned()];
        let outcome = edit(
            &env.ctx,
            "work",
            EditRequest {
                name: Some("Office".into()),
                ..EditRequest::default()
            },
            &mut |_| {},
        )
        .unwrap();
        assert!(outcome.rebuilt);
        assert!(
            outcome.warnings.iter().any(|w| w.contains("left in place")),
            "{:?}",
            outcome.warnings
        );
    }

    #[test]
    fn a_rename_of_an_instance_in_another_folder_stays_in_that_folder() {
        let env = Env::new();
        let instance = made(&env, "Work");
        let elsewhere = env.move_app_elsewhere(&instance);
        let outcome = edit(
            &env.ctx,
            "work",
            EditRequest {
                name: Some("Office".into()),
                ..EditRequest::default()
            },
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(outcome.instance.app_path, elsewhere.join("Office.app"));
        assert!(elsewhere.join("Office.app").is_dir());
        assert!(
            !elsewhere.join("Work.app").exists(),
            "the old app is removed"
        );
        assert!(!env.ctx.apps_dir.join("Office.app").exists());
    }

    #[test]
    fn an_icon_edit_of_an_instance_in_another_folder_builds_there() {
        let env = Env::new();
        let instance = made(&env, "Work");
        let elsewhere = env.move_app_elsewhere(&instance);
        let outcome = edit(
            &env.ctx,
            "work",
            EditRequest {
                badge: BadgeChange::Set("W".into()),
                ..EditRequest::default()
            },
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(outcome.instance.app_path, elsewhere.join("Work.app"));
        assert!(!env.ctx.apps_dir.join("Work.app").exists());
    }

    #[test]
    fn a_badge_only_edit_keeps_the_managed_custom_image() {
        let env = Env::new();
        made(&env, "Work");
        let png = env.dir.path().join("pic.png");
        fs::write(&png, b"1").unwrap();
        let with_image = edit(
            &env.ctx,
            "Work",
            EditRequest {
                icon: Some(IconChoice::Image(png)),
                ..Default::default()
            },
            &mut |_| {},
        )
        .unwrap();
        let IconKind::Custom { png_path } = with_image.instance.icon.kind.clone() else {
            panic!("custom icon expected")
        };
        assert!(png_path.is_file());

        let badged = edit(
            &env.ctx,
            "Work",
            EditRequest {
                badge: BadgeChange::Set("W".into()),
                ..Default::default()
            },
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(badged.instance.icon.badge.as_deref(), Some("W"));
        assert!(
            png_path.is_file(),
            "a badge change must not delete the custom image"
        );
        assert_eq!(badged.instance.icon.kind, with_image.instance.icon.kind);

        // The next rebuild (and clearing the badge) still finds the image.
        let cleared = edit(
            &env.ctx,
            "Work",
            EditRequest {
                badge: BadgeChange::Clear,
                ..Default::default()
            },
            &mut |_| {},
        )
        .unwrap();
        assert!(png_path.is_file());
        assert_eq!(
            cleared.instance.icon.kind,
            IconKind::Custom {
                png_path: png_path.clone()
            }
        );
        let stored = env.ctx.store.find("work").unwrap();
        assert!(matches!(&stored.icon.kind, IconKind::Custom { png_path: p } if p.is_file()));
    }

    #[cfg(unix)]
    #[test]
    fn same_app_recognizes_the_same_folder() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("A.app");
        fs::create_dir_all(&a).unwrap();
        let link = dir.path().join("link.app");
        std::os::unix::fs::symlink(&a, &link).unwrap();
        assert!(same_app(&a, &a));
        assert!(same_app(&a, &link));
        assert!(!same_app(&a, &dir.path().join("B.app")));
    }
}
