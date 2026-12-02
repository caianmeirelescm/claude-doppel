//! The build pipeline of [`MacPlatform`](super::MacPlatform): validate, copy, wrap, edit, icon, sign, verify,
//! swap, register. Nothing outside the temporary copy changes until the swap, so a failure at any earlier step
//! leaves the previous instance exactly as it was.

use std::fs;
use std::path::{Path, PathBuf};

use doppel_core::paths;
use doppel_core::{
    BuildOptions, BuildOutcome, BuildStep, Error, Instance, ProgressFn, Result, Version,
    validate_name,
};

use super::{MacPlatform, bundle, copy, guard, icon, lock, process, register, sign, swap, verify};

/// Suffix of the hidden folder the new app is assembled in, next to its final place.
const TMP_SUFFIX: &str = ".doppel-tmp.app";

/// Removes the temporary app on every exit path that did not reach the swap.
struct TmpApp {
    path: PathBuf,
    armed: bool,
}

impl TmpApp {
    fn remove_now(path: &Path) -> Result<()> {
        if path.symlink_metadata().is_ok() {
            fs::remove_dir_all(path).map_err(|e| Error::io(path, e))?;
        }
        Ok(())
    }
}

impl Drop for TmpApp {
    fn drop(&mut self) {
        if self.armed {
            let _ = Self::remove_now(&self.path);
        }
    }
}

/// Bundle ids end up in a plist, an AppleScript and a code signature: keep them to the safe alphabet.
fn validate_bundle_id(id: &str) -> Result<()> {
    let ok = !id.is_empty()
        && id.len() <= 155
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        && !id.starts_with('.')
        && !id.ends_with('.');
    if ok {
        Ok(())
    } else {
        Err(Error::Platform(format!("invalid bundle id {id:?}")))
    }
}

/// `<dest>/<name>.app`.
pub(super) fn final_path(dest: &Path, name: &str) -> PathBuf {
    dest.join(format!("{name}.app"))
}

/// Where one build of an instance assembles its app: `<dest>/.<name>.<instance key>.<pid>.doppel-tmp.app`. The key
/// is the instance id ([`lock::id_key`]) and the pid is the building process, so no two builds ever share a
/// staging folder, and [`clean_leftovers`] can tell whose leftover it is (and whether that build is still alive).
fn tmp_path(dest: &Path, name: &str, key: &str, pid: u32) -> PathBuf {
    dest.join(format!(".{name}.{key}.{pid}{TMP_SUFFIX}"))
}

/// The instance key of a staging folder name made by [`tmp_path`]; `None` for anything else, including the
/// key-less names of older versions.
fn parse_staging_key(file_name: &str) -> Option<&str> {
    let stem = file_name.strip_prefix('.')?.strip_suffix(TMP_SUFFIX)?;
    let mut parts = stem.rsplitn(3, '.');
    let (pid, key, name) = (parts.next()?, parts.next()?, parts.next()?);
    let is_pid = !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit());
    (is_pid && !name.is_empty() && lock::is_id_key(key)).then_some(key)
}

/// Removes the staging folders in `dest` whose key `is_dead` says no live build owns, and the key-less ones of
/// older versions. Returns how many were removed.
fn remove_leftovers(dest: &Path, mut is_dead: impl FnMut(&str) -> bool) -> Result<usize> {
    let entries = match fs::read_dir(dest) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(Error::io(dest, e)),
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let file_name = file_name.to_string_lossy();
        let dead = match parse_staging_key(&file_name) {
            Some(key) => is_dead(key),
            None => file_name.starts_with('.') && file_name.ends_with(TMP_SUFFIX),
        };
        if dead {
            TmpApp::remove_now(&entry.path())?;
            removed += 1;
        }
    }
    Ok(removed)
}

/// Removes the leftovers of interrupted builds in `dest`, except those of a build that is still running (it holds
/// the lock of its instance in `lock_dir`).
pub(super) fn clean_leftovers(dest: &Path, lock_dir: &Path) -> Result<usize> {
    remove_leftovers(dest, |key| !lock::is_held(lock_dir, key))
}

pub(super) fn build(
    platform: &MacPlatform,
    instance: &Instance,
    options: &BuildOptions,
    progress: ProgressFn<'_>,
) -> Result<BuildOutcome> {
    let config = platform.config();
    let home = config.home.as_deref();
    let mut warnings = Vec::new();

    // -- Validate ---------------------------------------------------------------------------------------------
    progress(BuildStep::Validate);
    let name = validate_name(&instance.name)?;
    validate_bundle_id(&instance.bundle_id)?;
    // One build of an instance at a time across processes (GUI, CLI, launcher-spawned rebuilds), held until this
    // function returns: staging and swap. It is declared first so it is dropped last, after the staging folder has
    // been cleaned up. A second builder fails fast. A caller that holds the lock itself (to also cover the
    // metadata update right after the build, and a delete) says so with `lock_held`.
    let _build_lock = if options.lock_held {
        None
    } else {
        Some(lock::acquire(&platform.lock_dir_path()?, instance)?)
    };
    guard::check_data_dir(&instance.data_dir, home)?;
    let data_dir = instance
        .data_dir
        .to_str()
        .ok_or_else(|| Error::Platform("the data directory path is not valid UTF-8".to_owned()))?;

    let claude_config_dir = instance
        .claude_config_dir
        .as_deref()
        .map(|dir| {
            dir.to_str().ok_or_else(|| {
                Error::Platform("the Claude config directory path is not valid UTF-8".to_owned())
            })
        })
        .transpose()?;

    let base = match &options.base {
        Some(base) => super::discover::validate_base(&base.path).map_err(Error::Platform)?,
        None => platform_base(platform)?,
    };
    guard::check_destination(&config.dest_dir, &base.path)?;
    fs::create_dir_all(&config.dest_dir).map_err(|e| Error::io(&config.dest_dir, e))?;

    let target = final_path(&config.dest_dir, &name);
    let key = lock::id_key(instance);
    let tmp = tmp_path(&config.dest_dir, &name, &key, std::process::id());
    let canonical = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    if canonical(&target) == canonical(&base.path) {
        return Err(Error::Platform(format!(
            "{} is the official app; refusing to overwrite it",
            target.display()
        )));
    }
    check_replaceable(&target, instance, options.adoption_source.as_deref())?;

    for app in [instance.app_path.as_path(), target.as_path()] {
        if app.is_dir() && process::is_app_running(app)? {
            if options.quit_if_running {
                process::quit_app(app, &instance.bundle_id)?;
            } else {
                return Err(Error::InstanceRunning(name));
            }
        }
    }

    // Everything that can fail cheaply fails before the copy.
    let identity = sign::resolve_identity(&options.signing, config.signing_keychain.as_deref())?;
    if identity.ad_hoc {
        warnings.push(
            "signed ad-hoc: macOS will not keep this app's privacy permissions between launches"
                .to_owned(),
        );
    }
    let entitlements = sign::plan_entitlements(&base.path)?;
    let launcher = platform.launcher_binary()?;

    // -- Copy -------------------------------------------------------------------------------------------------
    progress(BuildStep::Copy);
    // Leftovers of interrupted builds of this instance (we hold its lock, so none of them is alive).
    remove_leftovers(&config.dest_dir, |leftover| leftover == key)?;
    let mut guard_tmp = TmpApp {
        path: tmp.clone(),
        armed: true,
    };
    copy::clone_tree(&base.path, &tmp)?;
    let built_from_version = {
        let dict = bundle::read_info(&tmp)?;
        let text = bundle::version(&dict)
            .ok_or_else(|| Error::Platform("the copied app has no version".to_owned()))?;
        Version::parse(text)?
    };

    // -- Wrap -------------------------------------------------------------------------------------------------
    progress(BuildStep::Wrap);
    bundle::install_launcher(&tmp, &launcher)?;

    // -- Plist ------------------------------------------------------------------------------------------------
    progress(BuildStep::Plist);
    let mut dict = bundle::read_info(&tmp)?;
    let instance_id = instance.id.to_string();
    bundle::apply_instance_keys(
        &mut dict,
        &bundle::InstanceKeys {
            bundle_id: &instance.bundle_id,
            display_name: &name,
            instance_id: &instance_id,
            data_dir,
            claude_config_dir,
        },
    );
    bundle::write_info(&tmp, dict)?;

    // -- Icon -------------------------------------------------------------------------------------------------
    progress(BuildStep::Icon);
    icon::install(&base.path, &tmp, &instance.icon)?;

    // -- Sign -------------------------------------------------------------------------------------------------
    progress(BuildStep::Sign);
    let work = tempfile::tempdir()
        .map_err(|e| Error::Platform(format!("cannot create a temporary folder: {e}")))?;
    copy::clear_xattrs(&tmp)?;
    sign::sign_app(
        &tmp,
        &instance.bundle_id,
        &identity,
        &entitlements,
        work.path(),
    )?;

    // -- Verify -----------------------------------------------------------------------------------------------
    progress(BuildStep::Verify);
    verify::verify_bundle(&tmp)?;
    // An ad-hoc requirement is the hash of one binary (`cdhash`), so `Claude-bin` can never satisfy it: the
    // identifier match only exists with a real identity.
    if !identity.ad_hoc {
        verify::verify_real_binary(&tmp)?;
    }
    if config.amfi_smoke {
        verify::amfi_smoke_all(&tmp, work.path())?;
    }

    // -- Swap -------------------------------------------------------------------------------------------------
    progress(BuildStep::Swap);
    warnings.extend(swap::swap_in(&tmp, &target, platform.trasher_ref())?);
    guard_tmp.armed = false;

    // -- Register ---------------------------------------------------------------------------------------------
    progress(BuildStep::Register);
    if register::should_register(config.register, &config.dest_dir, home) {
        if let Err(e) = register::register(&target) {
            warnings.push(format!("the app was built, but registering it failed: {e}"));
        }
    }

    progress(BuildStep::Done);
    Ok(BuildOutcome {
        app_path: target,
        built_from_version,
        warnings,
    })
}

/// Refuses to replace an existing `target` app unless it is certainly this instance's own app. A hand-made or
/// foreign Claude copy that happens to sit at the same file name (say, an instance renamed to the file name of an
/// unregistered legacy copy, or an instance whose app was moved away and another app now sits at its registered
/// path) is never touched, and neither is another instance's app, whatever its bundle id.
///
/// `target` may be replaced when one of these holds:
///
/// * its `DoppelInstanceId` is this instance's id (its own previous build), which is the only way an ordinary
///   create, rebuild or edit replaces anything. The registered `app_path` proves nothing: for an in-place
///   rebuild it *is* `target`, so comparing the two would be comparing the app with itself;
/// * the build adopts a legacy copy and `target` is exactly that copy (`adoption_source`, by identity, not by
///   path text): the one explicit case of replacing an app that carries no instance id yet.
fn check_replaceable(
    target: &Path,
    instance: &Instance,
    adoption_source: Option<&Path>,
) -> Result<()> {
    if target.symlink_metadata().is_err() {
        return Ok(());
    }
    let own_build = bundle::read_info(target)
        .ok()
        .and_then(|dict| bundle::string(&dict, bundle::KEY_INSTANCE_ID).map(str::to_owned))
        .is_some_and(|id| id.eq_ignore_ascii_case(&instance.id.to_string()));
    let adopted_source = adoption_source.is_some_and(|source| paths::same_file(target, source));
    if own_build || adopted_source {
        Ok(())
    } else {
        Err(Error::Platform(format!(
            "{} already exists and is not this instance's app; refusing to replace it. Rename the instance or \
             move that app away",
            target.display()
        )))
    }
}

fn platform_base(platform: &MacPlatform) -> Result<doppel_core::BaseApp> {
    use doppel_core::Platform;
    platform.discover_base()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_ids_use_the_safe_alphabet() {
        for ok in [
            "com.anthropic.claudefordesktop.doppel.work",
            "com.anthropic.claudefordesktop.doppel.my-work-2",
        ] {
            assert!(validate_bundle_id(ok).is_ok(), "{ok}");
        }
        for bad in ["", ".x", "x.", "a b", "a\"b", "a;b", "é.x"] {
            assert!(validate_bundle_id(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn paths_follow_the_documented_scheme() {
        let dest = Path::new("/Applications");
        assert_eq!(
            final_path(dest, "Work"),
            Path::new("/Applications/Work.app")
        );
    }

    /// An app folder with this bundle id and, optionally, a `DoppelInstanceId`.
    fn fake_app(dir: &Path, file: &str, bundle_id: &str, instance_id: Option<&str>) -> PathBuf {
        let app = dir.join(file);
        fs::create_dir_all(app.join("Contents")).unwrap();
        let mut dict = plist::Dictionary::new();
        dict.insert("CFBundleIdentifier".into(), bundle_id.into());
        if let Some(id) = instance_id {
            dict.insert(bundle::KEY_INSTANCE_ID.into(), id.into());
        }
        bundle::write_info(&app, dict).unwrap();
        app
    }

    fn registered(dir: &Path, name: &str, app_path: &Path) -> Instance {
        use doppel_core::{IconSpec, NewInstance, Placement, Store};
        Store::in_dir(dir.join("store"))
            .add(NewInstance {
                name: name.to_owned(),
                icon: IconSpec::default(),
                update_check: None,
                claude_config_dir: None,
                placement: Placement::Derived {
                    app_path: app_path.to_path_buf(),
                    data_root: dir.join("data"),
                },
            })
            .unwrap()
    }

    #[test]
    fn only_the_instances_own_app_can_be_replaced() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let me = registered(dir, "Work", &dir.join("Work.app"));
        let id = me.id.to_string();

        // Nothing there: fine.
        assert!(check_replaceable(&dir.join("Work.app"), &me, None).is_ok());

        // An unregistered legacy copy in the Claude family is somebody else's app.
        let legacy = fake_app(
            dir,
            "Legacy.app",
            "com.anthropic.claudefordesktop.legacy",
            None,
        );
        let err = check_replaceable(&legacy, &me, None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("refusing to replace"), "{err}");

        // Another Doppel instance's app.
        let other = fake_app(
            dir,
            "Other.app",
            "com.anthropic.claudefordesktop.doppel.other",
            Some("00000000-0000-0000-0000-000000000000"),
        );
        assert!(check_replaceable(&other, &me, None).is_err());

        // Not an app at all, and the official app.
        fs::create_dir_all(dir.join("Plain.app")).unwrap();
        assert!(check_replaceable(&dir.join("Plain.app"), &me, None).is_err());
        let official = fake_app(dir, "Claude.app", bundle::OFFICIAL_BUNDLE_ID, None);
        assert!(check_replaceable(&official, &me, None).is_err());

        // Its own previous build.
        let own = fake_app(
            dir,
            "Mine.app",
            "com.anthropic.claudefordesktop.doppel.work",
            Some(&id),
        );
        assert!(check_replaceable(&own, &me, None).is_ok());
    }

    #[test]
    fn the_adoption_source_is_replaceable_by_identity_and_nothing_else_without_an_instance_id() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let legacy = fake_app(
            dir,
            "Legacy.app",
            "com.anthropic.claudefordesktop.legacy",
            None,
        );
        let stranger = fake_app(
            dir,
            "Stranger.app",
            "com.anthropic.claudefordesktop.x",
            None,
        );

        // An in-place adoption: the instance is registered at the legacy path and the build targets it.
        let me = registered(dir, "Legacy", &legacy);
        assert!(check_replaceable(&legacy, &me, Some(&legacy)).is_ok());
        assert!(check_replaceable(&stranger, &me, Some(&legacy)).is_err());

        // Renamed: the build targets another file name. Only the selected source of an adoption may be replaced.
        let renamed = registered(dir, "Renamed", &dir.join("Renamed.app"));
        assert!(check_replaceable(&legacy, &renamed, None).is_err());
        assert!(check_replaceable(&legacy, &renamed, Some(&legacy)).is_ok());
        assert!(check_replaceable(&stranger, &renamed, Some(&legacy)).is_err());

        // A different spelling of the same file counts as the same file, a lookalike does not.
        let alias = dir.join("alias.app");
        std::os::unix::fs::symlink(&legacy, &alias).unwrap();
        assert!(check_replaceable(&legacy, &renamed, Some(&alias)).is_ok());
        assert!(check_replaceable(&alias, &renamed, Some(&legacy)).is_ok());
        assert!(check_replaceable(&stranger, &renamed, Some(&alias)).is_err());
    }

    #[test]
    fn a_foreign_app_at_the_registered_path_is_never_replaced_by_a_normal_build() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        // The instance is registered at Work.app, but that app was moved away and someone else's app now sits at
        // the path. For an in-place rebuild the target is the registered path itself.
        let me = registered(dir, "Work", &dir.join("Work.app"));

        let foreign = fake_app(dir, "Work.app", "com.example.foreign", None);
        let err = check_replaceable(&foreign, &me, None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("refusing to replace"), "{err}");

        // Another Doppel instance's app (a different id) is just as foreign.
        fs::remove_dir_all(&foreign).unwrap();
        let other = fake_app(
            dir,
            "Work.app",
            "com.anthropic.claudefordesktop.doppel.work",
            Some("00000000-0000-0000-0000-000000000000"),
        );
        assert!(check_replaceable(&other, &me, None).is_err());
        assert!(
            other.join("Contents/Info.plist").is_file(),
            "a refused check must leave the app alone"
        );

        // Its own build is still fine.
        fs::remove_dir_all(&other).unwrap();
        let own = fake_app(
            dir,
            "Work.app",
            "com.anthropic.claudefordesktop.doppel.work",
            Some(&me.id.to_string()),
        );
        assert!(check_replaceable(&own, &me, None).is_ok());
    }

    #[test]
    fn a_build_fails_fast_while_another_process_builds_the_same_instance() {
        use doppel_core::Platform;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let apps = dir.join("apps");
        let locks = dir.join("locks");
        let platform = MacPlatform::new()
            .dest_dir(&apps)
            .data_root(dir.join("data"))
            .home(dir.join("home"))
            .lock_dir(&locks)
            // Never exists: should the lock not stop the build, it fails before anything is copied.
            .launcher_path(dir.join("no-launcher"))
            .register(false);
        let me = registered(dir, "Work", &apps.join("Work.app"));

        let held = lock::acquire(&locks, &me).unwrap();
        let err = platform
            .build(&me, &BuildOptions::default(), &mut |_| {})
            .unwrap_err()
            .to_string();
        assert!(err.contains("already being built"), "{err}");
        assert!(
            !apps.exists(),
            "a refused build must not touch the destination"
        );

        // Once the first build is over the second is not refused for that reason any more.
        drop(held);
        let err = platform
            .build(&me, &BuildOptions::default(), &mut |_| {})
            .unwrap_err()
            .to_string();
        assert!(!err.contains("already being built"), "{err}");
    }

    #[test]
    fn the_caller_can_hold_the_instance_lock_across_the_build_and_a_delete_is_refused_meanwhile() {
        use doppel_core::Platform;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let apps = dir.join("apps");
        let platform = MacPlatform::new()
            .dest_dir(&apps)
            .data_root(dir.join("data"))
            .home(dir.join("home"))
            .lock_dir(dir.join("locks"))
            .launcher_path(dir.join("no-launcher"))
            .register(false);
        let me = registered(dir, "Work", &apps.join("Work.app"));
        let app = fake_app(
            &apps,
            "Work.app",
            "com.anthropic.claudefordesktop.doppel.work",
            Some(&me.id.to_string()),
        );

        // The caller (the ops layer) holds the lock around the build and the store update.
        let held = platform.lock_instance(&me).unwrap();
        // A second process can neither build nor take the lock to delete.
        let err = platform.lock_instance(&me).err().expect("busy").to_string();
        assert!(err.contains("already being built"), "{err}");
        // The build does not take the lock again (it would fail against its own caller): it gets as far as the
        // missing launcher instead.
        let options = BuildOptions {
            lock_held: true,
            ..BuildOptions::default()
        };
        let err = platform
            .build(&me, &options, &mut |_| {})
            .unwrap_err()
            .to_string();
        assert!(!err.contains("already being built"), "{err}");
        assert!(app.exists());

        drop(held);
        assert!(platform.lock_instance(&me).is_ok());
    }

    #[test]
    fn staging_folders_are_unique_per_instance_and_per_process() {
        let dest = Path::new("/Applications");
        let key = "0123456789abcdef0123456789abcdef";
        let other = "fedcba9876543210fedcba9876543210";
        let a = tmp_path(dest, "Work", key, 100);
        assert_eq!(
            a,
            Path::new("/Applications/.Work.0123456789abcdef0123456789abcdef.100.doppel-tmp.app")
        );
        assert_ne!(a, tmp_path(dest, "Work", other, 100));
        assert_ne!(a, tmp_path(dest, "Work", key, 101));
        assert_eq!(
            parse_staging_key(".Work.v2.0123456789abcdef0123456789abcdef.100.doppel-tmp.app"),
            Some(key)
        );
        // The format of older versions has no key; anything else is not a staging folder.
        assert_eq!(parse_staging_key(".Work.doppel-tmp.app"), None);
        assert_eq!(parse_staging_key("Work.app"), None);
    }

    #[test]
    fn the_temporary_app_is_removed_unless_disarmed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".X.doppel-tmp.app");
        fs::create_dir_all(path.join("Contents")).unwrap();
        drop(TmpApp {
            path: path.clone(),
            armed: true,
        });
        assert!(!path.exists());

        fs::create_dir_all(&path).unwrap();
        drop(TmpApp {
            path: path.clone(),
            armed: false,
        });
        assert!(path.exists());
    }
}
