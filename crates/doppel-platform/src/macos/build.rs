//! The build pipeline of [`MacPlatform`](super::MacPlatform): validate, copy, wrap, edit, icon, sign, verify,
//! swap, register. Nothing outside the temporary copy changes until the swap, so a failure at any earlier step
//! leaves the previous instance exactly as it was.

use std::fs;
use std::path::{Path, PathBuf};

use doppel_core::{
    BuildOptions, BuildOutcome, BuildStep, Error, Instance, ProgressFn, Result, Version,
    validate_name,
};

use super::{MacPlatform, bundle, copy, guard, icon, process, register, sign, swap, verify};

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

fn tmp_path(dest: &Path, name: &str) -> PathBuf {
    dest.join(format!(".{name}{TMP_SUFFIX}"))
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
    guard::check_data_dir(&instance.data_dir, home)?;
    let data_dir = instance
        .data_dir
        .to_str()
        .ok_or_else(|| Error::Platform("the data directory path is not valid UTF-8".to_owned()))?;

    let base = match &options.base {
        Some(base) => super::discover::validate_base(&base.path).map_err(Error::Platform)?,
        None => platform_base(platform)?,
    };
    guard::check_destination(&config.dest_dir, &base.path)?;
    fs::create_dir_all(&config.dest_dir).map_err(|e| Error::io(&config.dest_dir, e))?;

    let target = final_path(&config.dest_dir, &name);
    let tmp = tmp_path(&config.dest_dir, &name);
    let canonical = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    if canonical(&target) == canonical(&base.path) {
        return Err(Error::Platform(format!(
            "{} is the official app; refusing to overwrite it",
            target.display()
        )));
    }
    if target.symlink_metadata().is_ok() {
        let replaceable = bundle::read_info(&target)
            .map(|dict| bundle::is_claude_instance(&dict))
            .unwrap_or(false);
        if !replaceable {
            return Err(Error::Platform(format!(
                "{} exists and is not a Claude instance; refusing to replace it",
                target.display()
            )));
        }
    }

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
    TmpApp::remove_now(&tmp)?; // a leftover of an interrupted build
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
        assert_eq!(
            tmp_path(dest, "Work"),
            Path::new("/Applications/.Work.doppel-tmp.app")
        );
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
