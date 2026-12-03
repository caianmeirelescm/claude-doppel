//! `doppel adopt`: take over a hand-made copy of Claude (a "legacy" instance) and rebuild it with the launcher.
//!
//! A legacy copy is the result of the manual recipe: the app was copied, its bundle id changed, the real
//! executable renamed to `Claude-bin` and `Contents/MacOS/Claude` replaced by a shell script that runs
//! `Claude-bin --user-data-dir=<dir>`. Adopting keeps its slug, bundle id, data directory and place, so the
//! login and the privacy permissions survive; then it is rebuilt so it gets the Doppel launcher.

use std::fs;
use std::path::{Path, PathBuf};

use doppel_core::{
    BuildStep, IconSpec, Instance, NewInstance, Placement, palette, paths, slugify, validate_name,
};

use crate::context::Context;
use crate::error::{CliError, Result};
use crate::inspect::{
    self, KEY_INSTANCE_ID, MAIN_BINARY, OFFICIAL_BUNDLE_ID, REAL_BINARY, parse_wrapper_data_dir,
};

use super::{Progress, build_instance_from, expand_path};

/// What was found in a legacy copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyApp {
    /// The app.
    pub app_path: PathBuf,
    /// Its file name without `.app`; the default instance name.
    pub name: String,
    /// Its bundle identifier.
    pub bundle_id: String,
    /// The `--user-data-dir` its wrapper passes.
    pub data_dir: PathBuf,
    /// The slug to keep.
    pub slug: String,
}

/// What [`adopt`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdoptOutcome {
    /// The adopted instance, rebuilt.
    pub instance: Instance,
    /// What was found in the legacy copy.
    pub legacy: LegacyApp,
    /// Non-fatal problems.
    pub warnings: Vec<String>,
}

/// The slug of a legacy copy: the last part of its bundle id after the official one (`...claudefordesktop.personal`
/// gives `personal`), or else its data directory name without the `Claude` prefix (`Claude-Personal` gives
/// `personal`).
pub fn legacy_slug(bundle_id: &str, data_dir: &Path) -> Result<String> {
    let suffix = bundle_id
        .strip_prefix(OFFICIAL_BUNDLE_ID)
        .and_then(|rest| rest.strip_prefix('.'))
        .map(str::to_ascii_lowercase)
        .filter(|s| doppel_core::is_valid_slug(s));
    if let Some(slug) = suffix {
        return Ok(slug);
    }
    let dir_name = data_dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stripped = dir_name
        .strip_prefix("Claude")
        .unwrap_or(&dir_name)
        .trim_start_matches(['-', '_', ' ']);
    let slug = slugify(stripped);
    if doppel_core::is_valid_slug(&slug) && slug != "instance" && !stripped.is_empty() {
        Ok(slug)
    } else {
        Err(CliError::Adopt(format!(
            "cannot work out a slug from the bundle id {bundle_id:?} or the data directory {}",
            data_dir.display()
        )))
    }
}

/// Examines a legacy copy without changing anything.
///
/// Fails with a message that says what is wrong when `app` is not a legacy copy: not an app bundle, the
/// official app, already a Doppel instance, a bundle id outside the official family, no `Claude-bin`, or a
/// main executable that is not a wrapper script naming a `--user-data-dir`.
pub fn inspect_legacy(app: &Path, home: Option<&Path>) -> Result<LegacyApp> {
    let adopt_err = |message: String| CliError::Adopt(message);
    if !app.is_dir() || app.extension().is_none_or(|e| e != "app") {
        return Err(adopt_err(format!("{} is not an app bundle", app.display())));
    }
    let dict = inspect::read_plist(app).map_err(adopt_err)?;
    if dict.contains_key(KEY_INSTANCE_ID) {
        return Err(adopt_err(format!(
            "{} was already built by Doppel; nothing to adopt (see `doppel list`)",
            app.display()
        )));
    }
    let bundle_id = inspect::plist_string(&dict, "CFBundleIdentifier")
        .ok_or_else(|| adopt_err(format!("{} has no bundle id", app.display())))?;
    if bundle_id == OFFICIAL_BUNDLE_ID {
        return Err(adopt_err(format!(
            "{} is the official Claude app, not a copy of it",
            app.display()
        )));
    }
    if !bundle_id.starts_with(&format!("{OFFICIAL_BUNDLE_ID}.")) {
        return Err(adopt_err(format!(
            "the bundle id {bundle_id:?} is not below {OFFICIAL_BUNDLE_ID}; this does not look like a copy of Claude"
        )));
    }
    if !inspect::macos_binary(app, REAL_BINARY).is_file() {
        return Err(adopt_err(format!(
            "{} has no Contents/MacOS/{REAL_BINARY}; this does not look like a manual copy",
            app.display()
        )));
    }
    let main = inspect::macos_binary(app, MAIN_BINARY);
    let script =
        fs::read(&main).map_err(|e| adopt_err(format!("cannot read {}: {e}", main.display())))?;
    if !script.starts_with(b"#!") {
        return Err(adopt_err(format!(
            "Contents/MacOS/{MAIN_BINARY} is not a wrapper script; this does not look like a manual copy"
        )));
    }
    let text = String::from_utf8_lossy(&script);
    let data_dir = parse_wrapper_data_dir(&text, home).ok_or_else(|| {
        adopt_err(format!(
            "the wrapper script Contents/MacOS/{MAIN_BINARY} has no readable --user-data-dir"
        ))
    })?;
    let slug = legacy_slug(&bundle_id, &data_dir)?;
    let name = app
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(LegacyApp {
        app_path: app.to_path_buf(),
        name,
        bundle_id,
        data_dir,
        slug,
    })
}

/// Adopts the legacy copy at `app` and rebuilds it with the launcher, in the folder where it already is.
///
/// Refuses when the app is running. Registers the instance with the white/orange icon preset. On failure
/// nothing is left in the store and the legacy copy is untouched.
pub fn adopt(
    ctx: &Context,
    app: &Path,
    name: Option<&str>,
    progress: Progress<'_>,
) -> Result<AdoptOutcome> {
    if !ctx.platform().strategy().signs_instances() {
        return Err(doppel_core::Error::Unsupported(
            "importing a hand-made copy of Claude on this system".to_owned(),
        )
        .into());
    }
    let app = expand_path(app)?;
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let legacy = inspect_legacy(&app, home.as_deref())?;
    ctx.require_base()?;

    let name = validate_name(name.unwrap_or(&legacy.name)).map_err(doppel_core::Error::from)?;
    let dest = app
        .parent()
        .ok_or_else(|| CliError::Adopt(format!("{} has no parent folder", app.display())))?
        .to_path_buf();
    let platform = ctx.platform_for(&dest)?;

    let instance = ctx.store.add(NewInstance {
        name,
        icon: IconSpec::preset(palette::WHITE_ORANGE),
        update_check: None,
        claude_config_dir: None,
        placement: Placement::Adopted {
            slug: legacy.slug.clone(),
            bundle_id: legacy.bundle_id.clone(),
            app_path: legacy.app_path.clone(),
            data_dir: legacy.data_dir.clone(),
        },
    })?;

    // What the user selected, as the file system knows it: the clean-up below only touches this very folder.
    let source_id = paths::file_id(&legacy.app_path);
    let result = (|| -> Result<(Instance, Vec<String>)> {
        if platform.is_running(&instance)? {
            return Err(doppel_core::Error::InstanceRunning(instance.name.clone()).into());
        }
        progress(BuildStep::Validate);
        let (built, mut warnings) = build_instance_from(
            ctx,
            platform.as_ref(),
            &instance,
            Some(&legacy.app_path),
            progress,
        )?;
        if !paths::same_app(&legacy.app_path, &built.app_path) {
            // A different name builds a new app next to the old one; the old one goes to the Trash. A legacy copy
            // has no instance id, so this is the explicit removal of exactly the selected copy: refused when
            // something else sits at that path now.
            let cleanup = if paths::file_id(&legacy.app_path) == source_id {
                platform.remove_adoption_source(&legacy.app_path, &legacy.bundle_id)
            } else {
                Err(doppel_core::Error::Platform(
                    "it is not the folder that was selected any more".to_owned(),
                ))
            };
            if let Err(e) = cleanup {
                warnings.push(format!(
                    "the new app is ready, but the old one at {} could not be moved to the Trash: {e}",
                    legacy.app_path.display()
                ));
            }
        }
        Ok((built, warnings))
    })();

    match result {
        Ok((instance, warnings)) => Ok(AdoptOutcome {
            instance,
            legacy,
            warnings,
        }),
        Err(error) => {
            let _ = ctx.store.remove(instance.id);
            Err(error)
        }
    }
}

// Hand-made copies are macOS apps with a shell wrapper.
#[cfg(all(test, unix))]
mod tests {
    use super::super::testing::Env;
    use super::*;
    use std::path::Path;

    const OFFICIAL_PLIST_ID: &str = "com.anthropic.claudefordesktop";

    fn legacy_fixture(
        dir: &Path,
        file: &str,
        bundle_id: &str,
        script: Option<&str>,
        extra: &[(&str, &str)],
    ) -> PathBuf {
        let app = dir.join(file);
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        let mut dict = plist::Dictionary::new();
        dict.insert("CFBundleIdentifier".into(), bundle_id.into());
        for (k, v) in extra {
            dict.insert((*k).into(), (*v).into());
        }
        plist::Value::Dictionary(dict)
            .to_file_xml(app.join("Contents/Info.plist"))
            .unwrap();
        if let Some(script) = script {
            fs::write(app.join("Contents/MacOS/Claude"), script).unwrap();
            fs::write(
                app.join("Contents/MacOS/Claude-bin"),
                [0xCF, 0xFA, 0xED, 0xFE],
            )
            .unwrap();
        }
        app
    }

    const SCRIPT: &str = "#!/bin/bash\nexec \"$(dirname \"$0\")/Claude-bin\" --user-data-dir=\"/data/Claude-Legacy\" \"$@\"\n";

    #[test]
    fn a_manual_copy_is_recognized_from_its_wrapper() {
        let dir = tempfile::tempdir().unwrap();
        let app = legacy_fixture(
            dir.path(),
            "Claude Legacy.app",
            "com.anthropic.claudefordesktop.legacytest",
            Some(SCRIPT),
            &[],
        );
        let found = inspect_legacy(&app, None).unwrap();
        assert_eq!(found.name, "Claude Legacy");
        assert_eq!(found.slug, "legacytest");
        assert_eq!(found.bundle_id, "com.anthropic.claudefordesktop.legacytest");
        assert_eq!(found.data_dir, Path::new("/data/Claude-Legacy"));
    }

    #[test]
    fn things_that_are_not_legacy_copies_are_refused_with_a_reason() {
        let dir = tempfile::tempdir().unwrap();
        let check = |app: &Path, needle: &str| {
            let err = inspect_legacy(app, None).unwrap_err().to_string();
            assert!(err.contains(needle), "{err:?} should contain {needle:?}");
        };
        check(&dir.path().join("missing.app"), "not an app bundle");
        let official = legacy_fixture(dir.path(), "A.app", OFFICIAL_PLIST_ID, Some(SCRIPT), &[]);
        check(&official, "official Claude app");
        let instance = legacy_fixture(
            dir.path(),
            "B.app",
            "com.anthropic.claudefordesktop.doppel.b",
            Some(SCRIPT),
            &[("DoppelInstanceId", "x")],
        );
        check(&instance, "already built by Doppel");
        let foreign = legacy_fixture(dir.path(), "C.app", "com.example.other", Some(SCRIPT), &[]);
        check(&foreign, "does not look like a copy");
        let no_scripts = legacy_fixture(
            dir.path(),
            "D.app",
            "com.anthropic.claudefordesktop.d",
            None,
            &[],
        );
        check(&no_scripts, "Claude-bin");
        let binary = legacy_fixture(
            dir.path(),
            "E.app",
            "com.anthropic.claudefordesktop.e",
            Some("not a script"),
            &[],
        );
        check(&binary, "not a wrapper script");
        let no_flag = legacy_fixture(
            dir.path(),
            "F.app",
            "com.anthropic.claudefordesktop.f",
            Some("#!/bin/sh\nexec x\n"),
            &[],
        );
        check(&no_flag, "--user-data-dir");
    }

    #[test]
    fn the_slug_comes_from_the_bundle_id_or_the_data_dir_name() {
        let dir = Path::new("/d/Claude-Personal");
        assert_eq!(
            legacy_slug("com.anthropic.claudefordesktop.Personal", dir).unwrap(),
            "personal"
        );
        // A suffix that cannot be a slug falls back to the data dir.
        assert_eq!(
            legacy_slug("com.anthropic.claudefordesktop.my.copy", dir).unwrap(),
            "personal"
        );
        assert_eq!(
            legacy_slug(
                "com.anthropic.claudefordesktop.x_y",
                Path::new("/d/Claude Work Two")
            )
            .unwrap(),
            "work-two"
        );
        assert!(legacy_slug("com.anthropic.claudefordesktop.x_y", Path::new("/d/Claude")).is_err());
    }

    #[test]
    fn adopt_keeps_identity_and_rebuilds_in_place() {
        let env = Env::new();
        let app = legacy_fixture(
            &env.ctx.apps_dir,
            "Claude Legacy.app",
            "com.anthropic.claudefordesktop.legacytest",
            Some(SCRIPT),
            &[],
        );
        let outcome = adopt(&env.ctx, &app, None, &mut |_| {}).unwrap();
        let instance = outcome.instance;
        assert_eq!(instance.slug, "legacytest");
        assert_eq!(
            instance.bundle_id,
            "com.anthropic.claudefordesktop.legacytest"
        );
        assert_eq!(instance.data_dir, Path::new("/data/Claude-Legacy"));
        assert_eq!(instance.name, "Claude Legacy");
        assert_eq!(instance.app_path, app);
        assert_eq!(instance.built_from_version.unwrap().as_str(), "2.0.0");
        assert_eq!(instance.icon, IconSpec::preset(palette::WHITE_ORANGE));
        assert_eq!(env.ctx.store.list().unwrap().len(), 1);
        // Rebuilt in place: no second app, and no delete of the old one.
        assert_eq!(env.events(), ["build Claude Legacy"]);
    }

    #[test]
    fn adopt_with_another_name_builds_a_new_app_and_removes_the_old_one() {
        let env = Env::new();
        let app = legacy_fixture(
            &env.ctx.apps_dir,
            "Claude Legacy.app",
            "com.anthropic.claudefordesktop.legacytest",
            Some(SCRIPT),
            &[],
        );
        let outcome = adopt(&env.ctx, &app, Some("Legacy"), &mut |_| {}).unwrap();
        assert_eq!(outcome.instance.name, "Legacy");
        assert_eq!(
            outcome.instance.app_path,
            env.ctx.apps_dir.join("Legacy.app")
        );
        assert!(!app.exists());
        // The copy that was selected is removed by its own explicit path (it has no instance id), not by `delete`.
        assert_eq!(
            env.events(),
            [
                "build Legacy",
                "remove adoption source com.anthropic.claudefordesktop.legacytest"
            ]
        );
        assert!(outcome.warnings.iter().all(|w| !w.contains("Trash")));
    }

    #[test]
    fn the_adoption_cleanup_leaves_a_folder_that_is_not_the_selected_one() {
        use super::super::testing::Hook;
        let env = Env::new();
        let app = legacy_fixture(
            &env.ctx.apps_dir,
            "Claude Legacy.app",
            "com.anthropic.claudefordesktop.legacytest",
            Some(SCRIPT),
            &[],
        );
        // Between the selection and the clean-up, someone replaces the folder at that path with another app.
        let swap = app.clone();
        env.log.lock().unwrap().on_poll = Some(Hook(Box::new(move || {
            let held = swap.with_extension("held");
            fs::rename(&swap, &held).unwrap();
            legacy_fixture(
                swap.parent().unwrap(),
                "Claude Legacy.app",
                "com.anthropic.claudefordesktop.stranger",
                Some(SCRIPT),
                &[],
            );
        })));
        let outcome = adopt(&env.ctx, &app, Some("Legacy"), &mut |_| {}).unwrap();
        assert!(app.is_dir(), "the other app at that path is not touched");
        assert!(
            !env.events().iter().any(|e| e.starts_with("remove")),
            "{:?}",
            env.events()
        );
        assert!(
            outcome
                .warnings
                .iter()
                .any(|w| w.contains("not the folder that was selected")),
            "{:?}",
            outcome.warnings
        );
    }

    #[test]
    fn adopt_refuses_an_identity_that_a_kept_profile_still_holds() {
        let env = Env::new();
        let app = legacy_fixture(
            &env.ctx.apps_dir,
            "Claude Legacy.app",
            "com.anthropic.claudefordesktop.legacytest",
            Some(SCRIPT),
            &[],
        );
        // A deleted instance (data kept) had the very slug and bundle id this copy has.
        let before = env
            .ctx
            .store
            .add(NewInstance {
                name: "Older".to_owned(),
                icon: IconSpec::default(),
                update_check: None,
                claude_config_dir: None,
                placement: Placement::Adopted {
                    slug: "legacytest".to_owned(),
                    bundle_id: "com.anthropic.claudefordesktop.legacytest".to_owned(),
                    app_path: env.ctx.apps_dir.join("Older.app"),
                    data_dir: env.dir.path().join("elsewhere/Claude-older"),
                },
            })
            .unwrap();
        env.ctx.store.remove_keeping_profile(before.id).unwrap();

        let err = adopt(&env.ctx, &app, None, &mut |_| {})
            .unwrap_err()
            .to_string();
        assert!(err.contains("doppel restore"), "{err}");
        assert!(err.contains(&before.id.to_string()), "{err}");
        assert!(env.ctx.store.list().unwrap().is_empty());
        assert_eq!(env.ctx.store.kept_profiles().unwrap().len(), 1);
        assert!(env.events().is_empty());
        assert!(app.is_dir());
    }

    #[test]
    fn adopt_refuses_a_running_app_and_leaves_no_trace() {
        let env = Env::new();
        let app = legacy_fixture(
            &env.ctx.apps_dir,
            "Claude Legacy.app",
            "com.anthropic.claudefordesktop.legacytest",
            Some(SCRIPT),
            &[],
        );
        env.log.lock().unwrap().running = vec![app.clone()];
        let err = adopt(&env.ctx, &app, None, &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains("running"), "{err}");
        assert!(env.ctx.store.list().unwrap().is_empty());
        assert!(env.events().is_empty());
        assert!(app.is_dir());
    }

    #[test]
    fn adopt_removes_the_entry_when_the_build_fails() {
        let env = Env::new();
        let app = legacy_fixture(
            &env.ctx.apps_dir,
            "Claude Legacy.app",
            "com.anthropic.claudefordesktop.legacytest",
            Some(SCRIPT),
            &[],
        );
        env.log.lock().unwrap().fail_builds = true;
        assert!(adopt(&env.ctx, &app, None, &mut |_| {}).is_err());
        assert!(env.ctx.store.list().unwrap().is_empty());
        assert!(app.is_dir());
    }

    #[test]
    fn adopt_needs_the_official_app() {
        let env = Env::with_base(None);
        let app = legacy_fixture(
            &env.ctx.apps_dir,
            "Claude Legacy.app",
            "com.anthropic.claudefordesktop.legacytest",
            Some(SCRIPT),
            &[],
        );
        let err = adopt(&env.ctx, &app, None, &mut |_| {}).unwrap_err();
        assert!(matches!(err, CliError::BaseMissing));
    }
}
