//! macOS backend: every instance is a signed copy of the official `Claude.app` ([`InstanceStrategy::BundleCopy`]).
//!
//! [`MacPlatform`] implements [`Platform`]. A build copies the base app with an APFS clone next to its final place,
//! puts the launcher in `Contents/MacOS/Claude` (the original becomes `Claude-bin`), edits the Info.plist,
//! renders the icon, signs with the validated recipe, verifies it and only then swaps the finished app in, moving
//! the previous one to the Trash. See the modules:
//!
//! * [`discover`]: finding the official app;
//! * [`bundle`]: Info.plist editing and the launcher install;
//! * [`copy`]: the clone;
//! * [`icon`]: `doppel-icons` integration;
//! * [`sign`]: identities, entitlements and the signing sequence;
//! * [`local_cert`]: the self-signed "Doppel Local Signing" certificate;
//! * [`verify`]: signature, designated requirement and the AMFI smoke test;
//! * [`swap`]: the atomic replacement and the [`Trasher`](swap::Trasher);
//! * [`register`]: Launch Services and the Dock;
//! * [`process`]: running state, quit and open.
//!
//! Where things go is configured with the builder methods of [`MacPlatform`]; the defaults are the real
//! `/Applications` and the user's Trash. Tests always point the destination at a temporary folder.

mod build;
pub mod bundle;
mod cmd;
pub mod copy;
pub mod discover;
pub mod guard;
pub mod icon;
pub mod local_cert;
pub mod process;
pub mod register;
pub mod sign;
pub mod swap;
pub mod verify;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::lock;
use doppel_core::{
    BaseApp, BuildOptions, BuildOutcome, Error, Instance, InstanceLock, InstanceStrategy,
    LocalSigningOutcome, LocalSigningSetup, LocalSigningStatus, Platform, ProgressFn, QuitMode,
    Result, SigningIdentity, Version,
};

pub use swap::{MoveToDir, SystemTrash, Trasher};

/// Backend name.
pub const NAME: &str = "macos";

/// Name of the launcher executable that ships next to the `doppel` binaries.
pub const LAUNCHER_FILE_NAME: &str = "doppel-launcher";

/// Settings of the macOS backend.
#[derive(Debug, Clone)]
pub struct MacConfig {
    /// Folder that receives the instances. Default `/Applications`.
    pub dest_dir: PathBuf,
    /// The compiled `doppel-launcher`. `None` looks next to the running executable (and one folder up, which is
    /// where `cargo` puts binaries relative to test executables).
    pub launcher_path: Option<PathBuf>,
    /// Register new apps with Launch Services and refresh the Dock. Only ever done when `dest_dir` is
    /// `/Applications` or `~/Applications`.
    pub register: bool,
    /// Folder that holds the data directories of instances (`~/Library/Application Support` by default).
    pub data_root: Option<PathBuf>,
    /// Official app to build from (`Settings::base_app_path`); `None` autodetects.
    pub base_app_path: Option<PathBuf>,
    /// The user's home folder (`$HOME` by default), used to recognize `~/Applications` and to protect the
    /// official app's data directory.
    pub home: Option<PathBuf>,
    /// Run the AMFI smoke test on `Claude-bin` and the helpers before the swap. Off by default: it starts each
    /// binary as a bare `--type=utility` subprocess with a throwaway data dir and `HOME`.
    pub amfi_smoke: bool,
    /// Keychain that holds the signing identities. `None` is the user's keychain search list (the login keychain),
    /// which is what the app uses. Tests point it at a temporary keychain, so that nothing of the user's is
    /// touched: identities are then looked up there only and `codesign` gets `--keychain`.
    pub signing_keychain: Option<PathBuf>,
    /// Folder that holds the per-instance build locks (`locks/<instance-id>.lock`). `None` uses `locks` inside
    /// the Doppel home (`$DOPPEL_HOME` or the default), next to the store, so every process that builds for the
    /// same store shares the same locks.
    pub lock_dir: Option<PathBuf>,
    /// Whether [`Platform::setup_local_signing`] adds the user-domain trust. Always on, except in tests that
    /// must leave the user's trust settings alone.
    pub trust_local_certificate: bool,
}

impl Default for MacConfig {
    fn default() -> Self {
        Self {
            dest_dir: PathBuf::from("/Applications"),
            launcher_path: None,
            register: true,
            data_root: None,
            base_app_path: None,
            home: std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|home| home.is_absolute()),
            amfi_smoke: false,
            signing_keychain: None,
            lock_dir: None,
            trust_local_certificate: true,
        }
    }
}

/// The macOS implementation of [`Platform`].
#[derive(Debug, Clone)]
pub struct MacPlatform {
    config: MacConfig,
    trasher: Arc<dyn Trasher>,
}

impl Default for MacPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl MacPlatform {
    /// A backend with the default configuration: `/Applications`, the system Trash, registration on.
    #[must_use]
    pub fn new() -> Self {
        Self::with_config(MacConfig::default())
    }

    /// A backend with an explicit configuration and the system Trash.
    #[must_use]
    pub fn with_config(config: MacConfig) -> Self {
        Self {
            config,
            trasher: Arc::new(SystemTrash),
        }
    }

    /// Sets the folder that receives instances.
    #[must_use]
    pub fn dest_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.config.dest_dir = dir.into();
        self
    }

    /// Sets the path of the compiled launcher.
    #[must_use]
    pub fn launcher_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.config.launcher_path = Some(path.into());
        self
    }

    /// Turns registration with Launch Services and the Dock refresh on or off.
    #[must_use]
    pub fn register(mut self, on: bool) -> Self {
        self.config.register = on;
        self
    }

    /// Sets the folder that holds instance data directories.
    #[must_use]
    pub fn data_root(mut self, dir: impl Into<PathBuf>) -> Self {
        self.config.data_root = Some(dir.into());
        self
    }

    /// Sets the official app to build from.
    #[must_use]
    pub fn base_app_path(mut self, path: Option<PathBuf>) -> Self {
        self.config.base_app_path = path;
        self
    }

    /// Overrides the home folder.
    #[must_use]
    pub fn home(mut self, home: impl Into<PathBuf>) -> Self {
        self.config.home = Some(home.into());
        self
    }

    /// Turns the AMFI smoke test of a build on or off.
    #[must_use]
    pub fn amfi_smoke(mut self, on: bool) -> Self {
        self.config.amfi_smoke = on;
        self
    }

    /// Sets the keychain that holds the signing identities (default: the keychain search list).
    #[must_use]
    pub fn signing_keychain(mut self, keychain: impl Into<PathBuf>) -> Self {
        self.config.signing_keychain = Some(keychain.into());
        self
    }

    /// Sets the folder that holds the per-instance build locks (default: `locks` in the Doppel home).
    #[must_use]
    pub fn lock_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.config.lock_dir = Some(dir.into());
        self
    }

    /// Turns the user-domain trust step of [`Platform::setup_local_signing`] on or off (on by default).
    #[must_use]
    pub fn trust_local_certificate(mut self, on: bool) -> Self {
        self.config.trust_local_certificate = on;
        self
    }

    /// Replaces where deleted and replaced apps go (the system Trash by default).
    #[must_use]
    pub fn trasher(mut self, trasher: Arc<dyn Trasher>) -> Self {
        self.trasher = trasher;
        self
    }

    /// The configuration in use.
    #[must_use]
    pub fn config(&self) -> &MacConfig {
        &self.config
    }

    pub(crate) fn trasher_ref(&self) -> &dyn Trasher {
        self.trasher.as_ref()
    }

    /// Folder for the data directory of an instance with this slug, below [`MacConfig::data_root`] (or the
    /// default data root).
    pub fn data_dir_for(&self, slug: &str) -> Result<PathBuf> {
        let root = match &self.config.data_root {
            Some(root) => root.clone(),
            None => doppel_core::default_data_root()?,
        };
        Ok(doppel_core::data_dir_for(&root, slug))
    }

    /// Where the app of an instance with this name is built: `<dest_dir>/<name>.app`.
    #[must_use]
    pub fn app_path_for(&self, name: &str) -> PathBuf {
        build::final_path(&self.config.dest_dir, name)
    }

    /// The folder of the build locks, see [`MacConfig::lock_dir`].
    pub fn lock_dir_path(&self) -> Result<PathBuf> {
        match &self.config.lock_dir {
            Some(dir) => Ok(dir.clone()),
            None => Ok(doppel_core::doppel_home()?.join(lock::LOCK_DIR_NAME)),
        }
    }

    /// Finds the compiled launcher.
    pub(crate) fn launcher_binary(&self) -> Result<PathBuf> {
        let candidates: Vec<PathBuf> = match &self.config.launcher_path {
            Some(path) => vec![path.clone()],
            None => {
                let exe = std::env::current_exe().map_err(|e| {
                    Error::Platform(format!("cannot locate the running executable: {e}"))
                })?;
                let dir = exe.parent().unwrap_or(Path::new("."));
                let mut list = vec![dir.join(LAUNCHER_FILE_NAME)];
                if let Some(parent) = dir.parent() {
                    list.push(parent.join(LAUNCHER_FILE_NAME));
                }
                list
            }
        };
        candidates
            .iter()
            .find(|path| path.is_file())
            .cloned()
            .ok_or_else(|| {
                Error::Platform(format!(
                    "the doppel-launcher executable was not found (looked at {})",
                    candidates
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            })
    }
}

impl Platform for MacPlatform {
    fn strategy(&self) -> InstanceStrategy {
        InstanceStrategy::BundleCopy
    }

    fn discover_base(&self) -> Result<BaseApp> {
        discover::discover(
            self.config.base_app_path.as_deref(),
            self.config.home.as_deref(),
        )
    }

    fn base_version(&self) -> Result<Version> {
        Ok(self.discover_base()?.version)
    }

    fn validate_base(&self, path: &Path) -> Result<BaseApp> {
        discover::validate_base(path).map_err(Error::Platform)
    }

    fn base_icon(&self, base: &BaseApp) -> Result<PathBuf> {
        let file_name = bundle::icon_file_name(&bundle::read_info(&base.path)?);
        Ok(base.path.join("Contents/Resources").join(file_name))
    }

    fn build(
        &self,
        instance: &Instance,
        options: &BuildOptions,
        progress: ProgressFn<'_>,
    ) -> Result<BuildOutcome> {
        build::build(self, instance, options, progress)
    }

    fn lock_instance(&self, instance: &Instance) -> Result<Box<dyn InstanceLock>> {
        Ok(Box::new(lock::acquire(&self.lock_dir_path()?, instance)?))
    }

    fn delete(&self, instance: &Instance, keep_data: bool) -> Result<Vec<String>> {
        let app = &instance.app_path;
        let mut warnings = Vec::new();
        // Check everything before moving anything, so a refusal never leaves a half-deleted instance.
        if !keep_data {
            guard::check_data_dir(&instance.data_dir, self.config.home.as_deref())?;
        }
        // The registered path only proves where the app used to be. What sits there now is trashed only when it
        // is the app built for this very instance; anything else (another instance, a hand-made copy, a file)
        // belongs to someone else and stays, and the user is told.
        let own_app = if app.symlink_metadata().is_err() {
            false
        } else if bundle::is_built_for(app, &instance.id.to_string()) {
            true
        } else {
            warnings.push(format!(
                "{} is not the app of {:?} (it was moved or replaced), so it was left in place",
                app.display(),
                instance.name
            ));
            false
        };
        if own_app && process::is_app_running(app)? {
            return Err(Error::InstanceRunning(instance.name.clone()));
        }
        if own_app {
            self.trasher.trash(app)?;
        }
        if !keep_data && instance.data_dir.symlink_metadata().is_ok() {
            self.trasher.trash(&instance.data_dir)?;
        }
        Ok(warnings)
    }

    fn remove_adoption_source(&self, source: &Path, bundle_id: &str) -> Result<()> {
        if source.symlink_metadata().is_err() {
            return Ok(());
        }
        let is_link = source
            .symlink_metadata()
            .is_ok_and(|meta| meta.file_type().is_symlink());
        let selected_copy = !is_link
            && bundle::read_info(source).is_ok_and(|dict| {
                bundle::is_claude_instance(&dict)
                    && !dict.contains_key(bundle::KEY_INSTANCE_ID)
                    && bundle::string(&dict, bundle::KEY_BUNDLE_ID)
                        .is_some_and(|id| id.eq_ignore_ascii_case(bundle_id))
            });
        if !selected_copy {
            return Err(Error::Platform(format!(
                "{} is not the hand-made copy that was adopted; it was left in place",
                source.display()
            )));
        }
        if process::is_app_running(source)? {
            return Err(Error::Platform(format!(
                "{} is running; quit it, then move it to the Trash yourself",
                source.display()
            )));
        }
        self.trasher.trash(source)
    }

    fn is_running(&self, instance: &Instance) -> Result<bool> {
        process::is_app_running(&instance.app_path)
    }

    fn quit(&self, instance: &Instance, mode: QuitMode) -> Result<()> {
        match mode {
            QuitMode::Ask => process::quit_app(&instance.app_path, &instance.bundle_id),
            QuitMode::Force => Err(Error::Unsupported("forcing an app to quit".to_owned())),
        }
    }

    fn launch(&self, instance: &Instance) -> Result<()> {
        process::open_app(&instance.app_path)
    }

    fn launch_official(&self, base: &BaseApp) -> Result<()> {
        // `open -a <app>` and nothing else: no `--args`, no `--env`, so Claude uses its own profile.
        process::open_app(&base.path)
    }

    fn launch_skipping_update_check(&self, instance: &Instance) -> Result<()> {
        process::open_app_with_env(&instance.app_path, &[("DOPPEL_SKIP_UPDATE_CHECK", "1")])
    }

    fn signing_identities(&self) -> Result<Vec<SigningIdentity>> {
        sign::list_identities_in(self.config.signing_keychain.as_deref())
    }

    fn local_signing_status(&self) -> Result<LocalSigningStatus> {
        local_cert::local_identity_status(self.config.signing_keychain.as_deref())
    }

    fn setup_local_signing(&self, options: &LocalSigningSetup) -> Result<LocalSigningOutcome> {
        local_cert::create_local_identity(&local_cert::LocalCertOptions {
            keychain: self.config.signing_keychain.clone(),
            trust: self.config.trust_local_certificate,
            renew: options.renew,
        })
    }
}

/// Removes the leftovers of interrupted builds in `dest` (hidden `*.doppel-tmp.app` folders), except those of a
/// build that is running right now: every build holds a lock in `lock_dir` (see [`MacConfig::lock_dir`]) and its
/// staging folder is left alone while that lock is held.
///
/// Returns how many were removed. A build already cleans up its own instance's leftovers; this is housekeeping.
pub fn clean_leftovers(dest: &Path, lock_dir: &Path) -> Result<usize> {
    build::clean_leftovers(dest, lock_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_point_at_the_real_applications_folder() {
        let config = MacConfig::default();
        assert_eq!(config.dest_dir, Path::new("/Applications"));
        assert!(config.register);
        assert!(!config.amfi_smoke);
        assert_eq!(config.signing_keychain, None);
        assert!(config.trust_local_certificate);
    }

    #[test]
    fn the_builder_sets_every_option() {
        let platform = MacPlatform::new()
            .dest_dir("/tmp/apps")
            .launcher_path("/tmp/launcher")
            .register(false)
            .data_root("/tmp/data")
            .home("/tmp/home")
            .base_app_path(Some("/tmp/Claude.app".into()))
            .amfi_smoke(true);
        let config = platform.config();
        assert_eq!(config.dest_dir, Path::new("/tmp/apps"));
        assert_eq!(
            config.launcher_path.as_deref(),
            Some(Path::new("/tmp/launcher"))
        );
        assert!(!config.register);
        assert_eq!(config.data_root.as_deref(), Some(Path::new("/tmp/data")));
        assert_eq!(config.home.as_deref(), Some(Path::new("/tmp/home")));
        assert!(config.amfi_smoke);
        assert_eq!(
            platform.app_path_for("Work"),
            Path::new("/tmp/apps/Work.app")
        );
        assert_eq!(
            platform.data_dir_for("work").unwrap(),
            Path::new("/tmp/data/Claude-work")
        );
        assert_eq!(platform.strategy(), InstanceStrategy::BundleCopy);
    }

    #[test]
    fn a_missing_launcher_is_a_clear_error() {
        let platform = MacPlatform::new().launcher_path("/definitely/not/here/doppel-launcher");
        let err = platform.launcher_binary().unwrap_err();
        assert!(err.to_string().contains("doppel-launcher"), "{err}");
    }

    /// A platform that trashes into `<dir>/trash`, with `<dir>/home` as the home folder (nothing real is touched).
    fn trashing_platform(dir: &Path) -> MacPlatform {
        MacPlatform::new()
            .home(dir.join("home"))
            .trasher(Arc::new(MoveToDir(dir.join("trash"))))
    }

    /// An app folder with this bundle id and, optionally, a `DoppelInstanceId`.
    fn fake_app(dir: &Path, file: &str, bundle_id: &str, instance_id: Option<&str>) -> PathBuf {
        let app = dir.join(file);
        std::fs::create_dir_all(app.join("Contents")).unwrap();
        let mut dict = plist::Dictionary::new();
        dict.insert("CFBundleIdentifier".into(), bundle_id.into());
        if let Some(id) = instance_id {
            dict.insert(bundle::KEY_INSTANCE_ID.into(), id.into());
        }
        bundle::write_info(&app, dict).unwrap();
        app
    }

    fn registered(dir: &Path, name: &str, app_path: &Path) -> Instance {
        use doppel_core::{DataLayout, IconSpec, NewInstance, Placement, Store};
        Store::in_dir(dir.join("store"))
            .add(NewInstance {
                name: name.to_owned(),
                icon: IconSpec::default(),
                update_check: None,
                claude_config_dir: None,
                placement: Placement::Derived {
                    app_path: app_path.to_path_buf(),
                    data: DataLayout::new(dir.join("data")),
                },
            })
            .unwrap()
    }

    fn trashed(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir.join("trash"))
            .map(|entries| {
                entries
                    .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn deleting_trashes_the_instances_own_app_and_data() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let me = registered(dir, "Work", &dir.join("Work.app"));
        fake_app(
            dir,
            "Work.app",
            &me.bundle_id,
            Some(&me.id.to_string().to_uppercase()),
        );
        std::fs::create_dir_all(&me.data_dir).unwrap();

        let warnings = trashing_platform(dir).delete(&me, false).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(!dir.join("Work.app").exists());
        assert!(!me.data_dir.exists());
        assert_eq!(trashed(dir).len(), 2, "{:?}", trashed(dir));
    }

    #[test]
    fn deleting_never_trashes_an_app_that_is_not_the_instances_own() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let me = registered(dir, "Work", &dir.join("Work.app"));
        std::fs::create_dir_all(&me.data_dir).unwrap();
        let platform = trashing_platform(dir);

        // The registered app was moved away, and something else sits at its path now.
        let foreign: [(&str, Option<&str>); 3] = [
            (
                "another Doppel instance",
                Some("00000000-0000-0000-0000-000000000000"),
            ),
            ("a hand-made copy", None),
            ("a different app", None),
        ];
        for (what, other_id) in foreign {
            let bundle_id = if what == "a different app" {
                "com.example.other"
            } else {
                "com.anthropic.claudefordesktop.legacy"
            };
            let occupant = fake_app(dir, "Work.app", bundle_id, other_id);
            let warnings = platform.delete(&me, true).unwrap();
            assert!(occupant.is_dir(), "{what} was trashed");
            assert!(trashed(dir).is_empty(), "{what}: {:?}", trashed(dir));
            assert_eq!(warnings.len(), 1, "{what}: {warnings:?}");
            assert!(warnings[0].contains("left in place"), "{warnings:?}");
            std::fs::remove_dir_all(&occupant).unwrap();
        }

        // A plain file there is left alone too, and the data of the entry still goes when it was asked for.
        std::fs::write(dir.join("Work.app"), "not an app").unwrap();
        let warnings = platform.delete(&me, false).unwrap();
        assert!(dir.join("Work.app").is_file());
        assert_eq!(warnings.len(), 1);
        assert!(!me.data_dir.exists(), "the entry's own data is removed");
        assert_eq!(trashed(dir), ["Claude-work"]);
    }

    #[test]
    fn a_missing_app_is_not_a_problem() {
        let tmp = tempfile::tempdir().unwrap();
        let me = registered(tmp.path(), "Work", &tmp.path().join("Work.app"));
        let warnings = trashing_platform(tmp.path()).delete(&me, true).unwrap();
        assert!(warnings.is_empty());
    }

    #[test]
    fn the_adoption_source_is_trashed_only_when_it_is_the_selected_legacy_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let platform = trashing_platform(dir);
        let legacy_id = "com.anthropic.claudefordesktop.legacy";
        let legacy = fake_app(dir, "Legacy.app", legacy_id, None);

        // Another copy, a Doppel-built app and an app of another family are refused.
        let other_copy = fake_app(
            dir,
            "Other.app",
            "com.anthropic.claudefordesktop.other",
            None,
        );
        let built = fake_app(
            dir,
            "Built.app",
            legacy_id,
            Some("00000000-0000-0000-0000-000000000001"),
        );
        let stranger = fake_app(dir, "Stranger.app", "com.example.legacy", None);
        for refused in [&other_copy, &built, &stranger] {
            let err = platform
                .remove_adoption_source(refused, legacy_id)
                .unwrap_err()
                .to_string();
            assert!(err.contains("not the hand-made copy"), "{err}");
            assert!(refused.is_dir());
        }
        assert!(trashed(dir).is_empty());

        // A link to the selected copy is not the selected copy.
        let link = dir.join("Link.app");
        std::os::unix::fs::symlink(&legacy, &link).unwrap();
        assert!(platform.remove_adoption_source(&link, legacy_id).is_err());
        assert!(legacy.is_dir());

        platform.remove_adoption_source(&legacy, legacy_id).unwrap();
        assert!(!legacy.exists());
        assert_eq!(trashed(dir), ["Legacy.app"]);
        // Gone already: nothing to do.
        platform.remove_adoption_source(&legacy, legacy_id).unwrap();
    }

    #[test]
    fn leftovers_are_cleaned_but_apps_and_running_builds_are_not() {
        use doppel_core::{DataLayout, IconSpec, NewInstance, Placement, Store};
        use std::fs;

        let dir = tempfile::tempdir().unwrap();
        let apps = dir.path().join("apps");
        let locks = dir.path().join("locks");
        let store = Store::in_dir(dir.path().join("store"));
        let new = |name: &str| {
            store
                .add(NewInstance {
                    name: name.to_owned(),
                    icon: IconSpec::default(),
                    update_check: None,
                    claude_config_dir: None,
                    placement: Placement::Derived {
                        app_path: apps.join(format!("{name}.app")),
                        data: DataLayout::new(dir.path().join("data")),
                    },
                })
                .unwrap()
        };
        let (busy, idle) = (new("Busy"), new("Idle"));
        let key = |i: &Instance| i.id.simple().to_string();
        let staging = |i: &Instance, pid: u32| {
            apps.join(format!(".{}.{}.{pid}.doppel-tmp.app", i.name, key(i)))
        };
        for leftover in [
            staging(&busy, 1),
            staging(&idle, 2),
            apps.join(".Old.doppel-tmp.app"),
        ] {
            fs::create_dir_all(leftover.join("Contents")).unwrap();
        }
        fs::create_dir_all(apps.join("Idle.app/Contents")).unwrap();

        // A build of "Busy" is running: its staging folder stays, everything dead goes.
        let running = lock::acquire(&locks, &busy).unwrap();
        assert_eq!(clean_leftovers(&apps, &locks).unwrap(), 2);
        assert!(staging(&busy, 1).exists());
        assert!(!staging(&idle, 2).exists());
        assert!(!apps.join(".Old.doppel-tmp.app").exists());
        assert!(apps.join("Idle.app").exists());

        // When it is over, the next housekeeping removes it too.
        drop(running);
        assert_eq!(clean_leftovers(&apps, &locks).unwrap(), 1);
        assert!(!staging(&busy, 1).exists());
        assert_eq!(
            clean_leftovers(&dir.path().join("missing"), &locks).unwrap(),
            0
        );
    }
}
