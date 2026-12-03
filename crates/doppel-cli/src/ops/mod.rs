//! The operations of the command line as plain functions: each takes a [`Context`] and returns structured
//! results, so the GUI can call the same code and show its own progress.
//!
//! Operations that build an app take a `progress` callback that is called once when each
//! [`BuildStep`](doppel_core::BuildStep) starts.

use std::path::{Path, PathBuf};

use doppel_core::{BuildOptions, BuildStep, Instance, Platform};

use crate::context::Context;
use crate::error::{CliError, Result};

pub mod adopt;
pub mod create;
pub mod delete;
pub mod doctor;
pub mod edit;
pub mod list;
pub mod login;
pub mod rebuild;
pub mod restore;
pub mod settings;
pub mod signing;

/// A progress callback for builds.
pub type Progress<'a> = &'a mut dyn FnMut(BuildStep);

/// Builds `instance` with `platform` and records the result in the store: the app path, the version it was
/// built from, and a cleared "skipped version". Returns the updated instance and the build warnings.
///
/// The build and the store update happen under one per-instance lock ([`Platform::lock_instance`]), so a delete
/// from another process cannot slip in between them; a second process fails fast ("already being built").
///
/// The official app must be installed ([`CliError::BaseMissing`] otherwise).
pub(crate) fn build_instance(
    ctx: &Context,
    platform: &dyn Platform,
    instance: &Instance,
    progress: Progress<'_>,
) -> Result<(Instance, Vec<String>)> {
    build_instance_from(ctx, platform, instance, None, progress)
}

/// Like [`build_instance`] for an adoption: `adoption_source` is the hand-made copy being adopted, the only
/// other app (besides the instance's own previous build) the build may replace.
///
/// `instance` is only a snapshot taken before this call, which may have waited (for the lock, for the instance to
/// quit). Once the lock is held the entry is read again and the build uses *that*: if the instance was deleted in
/// the meantime nothing is built (a build from the stale snapshot would install an app no store entry knows), and
/// if it changed (another edit or rebuild finished first) the store's current entry wins. An edit writes its
/// changes to the store before it builds, so they are part of that entry.
pub(crate) fn build_instance_from(
    ctx: &Context,
    platform: &dyn Platform,
    instance: &Instance,
    adoption_source: Option<&Path>,
    progress: Progress<'_>,
) -> Result<(Instance, Vec<String>)> {
    let base = ctx.require_base()?;
    let settings = ctx.settings()?;
    let (base_path, base_family) = (base.path.clone(), base.package_family.clone());
    // Held until the store knows the result; dropped last.
    let _lock = platform.lock_instance(instance)?;
    let current = current_entry(ctx, instance)?;
    let instance = &current;
    let options = BuildOptions {
        base: Some(base),
        signing: settings.signing.clone(),
        quit_if_running: false,
        adoption_source: adoption_source.map(Path::to_path_buf),
        lock_held: true,
    };
    let outcome = platform.build(instance, &options, progress)?;
    let updated = ctx.store.update(instance.id, |i| {
        i.app_path = outcome.app_path.clone();
        i.built_from_version = outcome.built_from_version.clone();
        i.skipped_version = None;
        Ok(())
    })?;
    // Remember where the official app was found, so the launcher can look for updates there without searching. An
    // instance that follows the official app has no use for the path (a packaged app moves with every update); the
    // package family is what finds it again. Bookkeeping only: a failure to save it must not fail a build that
    // succeeded.
    let mut resolved = settings.clone();
    if platform.strategy().needs_rebuild_on_update() {
        resolved.resolved_base_app_path = Some(base_path);
    }
    if base_family.is_some() {
        resolved.base_package_family = base_family;
    }
    if resolved != settings {
        let _ = ctx.store.update_settings(|s| {
            s.resolved_base_app_path = resolved.resolved_base_app_path;
            s.base_package_family = resolved.base_package_family;
        });
    }
    Ok((updated, outcome.warnings))
}

/// The store's entry for `snapshot`, read under the instance lock (see [`build_instance_from`]).
fn current_entry(ctx: &Context, snapshot: &Instance) -> Result<Instance> {
    let Some(current) = ctx.store.get(snapshot.id)? else {
        return Err(CliError::invalid(format!(
            "{:?} was deleted while it waited to be built; nothing was built",
            snapshot.name
        )));
    };
    // The backend was made for the folder the app lived in; another folder means a move happened meanwhile.
    let folder = |path: &Path| path.parent().map(Path::to_path_buf);
    if let (Some(before), Some(now)) = (folder(&snapshot.app_path), folder(&current.app_path)) {
        if !doppel_core::paths::same_dir(&before, &now) {
            return Err(CliError::invalid(format!(
                "{:?} was moved to {} while it waited to be built; nothing was built, try again",
                current.name,
                now.display()
            )));
        }
    }
    Ok(current)
}

/// The variable that holds the home folder.
const HOME_ENV: &str = if cfg!(windows) { "USERPROFILE" } else { "HOME" };

/// Expands a leading `~` and makes the path absolute (without touching the disk).
pub fn expand_path(path: &Path) -> Result<PathBuf> {
    let text = path.to_string_lossy();
    let expanded =
        if text == "~" || text.starts_with("~/") || (cfg!(windows) && text.starts_with(r"~\")) {
            let home = std::env::var_os(HOME_ENV)
                .map(PathBuf::from)
                .filter(|h| h.is_absolute())
                .ok_or_else(|| {
                    CliError::invalid(format!("cannot expand `~`: {HOME_ENV} is not set"))
                })?;
            home.join(text[1..].trim_start_matches(std::path::is_separator))
        } else {
            path.to_path_buf()
        };
    std::path::absolute(&expanded)
        .map_err(|e| CliError::invalid(format!("invalid path {}: {e}", expanded.display())))
}

#[cfg(test)]
pub(crate) mod testing {
    //! A fake backend and a temporary context for the unit tests of the operations.

    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};

    use doppel_core::{
        BaseApp, BuildOptions, BuildOutcome, BuildStep, Error, Instance, InstanceStrategy,
        LocalSigningAction, LocalSigningOutcome, LocalSigningSetup, LocalSigningStatus, LoginMode,
        Platform, ProgressFn, QuitMode, Result as CoreResult, SigningIdentity, Store, Version,
    };

    use crate::context::{Context, PlatformFactory};

    /// A closure the test wants run at a given moment.
    pub struct Hook(pub Box<dyn FnOnce() + Send>);

    impl std::fmt::Debug for Hook {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("Hook")
        }
    }

    /// What the fake backend did, in order.
    #[derive(Debug, Default)]
    pub struct Log {
        pub events: Vec<String>,
        pub running: Vec<PathBuf>,
        pub fail_builds: bool,
        pub running_polls: usize,
        pub local_signing: Option<LocalSigningStatus>,
        /// Ids of the instances whose per-instance lock is held (see `Platform::lock_instance`).
        pub locked: Vec<uuid::Uuid>,
        /// What the locks saw: `lock <name>` when taken and `unlock <name> ...` when released, with what the
        /// store held for the instance at that moment (so a test can tell the store update ran under the lock).
        pub lock_events: Vec<String>,
        /// The `lock_held` option of every build.
        pub builds_lock_held: Vec<bool>,
        /// Reads the store when a lock is released.
        pub probe: Option<Store>,
        /// Runs once, the next time the running state is polled (a stand-in for another process that does
        /// something while a rebuild waits for the instance to quit).
        pub on_poll: Option<Hook>,
        /// What the next deletes report as warnings (an app at the registered path that was not the instance's).
        pub delete_warnings: Vec<String>,
        /// Package family of the official app; set, the backend makes shortcuts instead of copies.
        pub package_family: Option<String>,
        /// Where the data of every instance really is, when that is not its data folder.
        pub physical_data: Option<PathBuf>,
    }

    /// The fake per-instance lock: it only exists once per instance, like the real one.
    struct FakeLock {
        log: Arc<Mutex<Log>>,
        id: uuid::Uuid,
        name: String,
    }

    impl doppel_core::InstanceLock for FakeLock {}

    impl Drop for FakeLock {
        fn drop(&mut self) {
            let mut log = self.log.lock().unwrap();
            log.locked.retain(|id| *id != self.id);
            let seen = match &log.probe {
                Some(store) => match store.find(&self.id.to_string()) {
                    Ok(i) => format!(
                        "in_store=true built_from={:?}",
                        i.built_from_version.map(|v| v.as_str().to_owned())
                    ),
                    Err(_) => "in_store=false".to_owned(),
                },
                None => String::new(),
            };
            log.lock_events.push(format!("unlock {} {seen}", self.name));
        }
    }

    #[derive(Debug, Clone)]
    pub struct Fake {
        pub dest: PathBuf,
        pub base: Option<Version>,
        pub log: Arc<Mutex<Log>>,
    }

    impl Platform for Fake {
        fn strategy(&self) -> InstanceStrategy {
            if self.log.lock().unwrap().package_family.is_some() {
                InstanceStrategy::Shortcut
            } else {
                InstanceStrategy::BundleCopy
            }
        }
        fn login_mode(&self) -> LoginMode {
            match self.strategy() {
                InstanceStrategy::BundleCopy => LoginMode::QuitOthers,
                InstanceStrategy::Shortcut => LoginMode::PasteLink,
            }
        }
        fn discover_base(&self) -> CoreResult<BaseApp> {
            match &self.base {
                Some(version) => Ok(BaseApp {
                    path: PathBuf::from("/fake/Claude.app"),
                    version: version.clone(),
                    package_family: self.log.lock().unwrap().package_family.clone(),
                }),
                None => Err(Error::BaseAppNotFound),
            }
        }
        fn base_version(&self) -> CoreResult<Version> {
            Ok(self.discover_base()?.version)
        }
        fn validate_base(&self, path: &Path) -> CoreResult<BaseApp> {
            Ok(BaseApp {
                path: path.to_path_buf(),
                ..self.discover_base()?
            })
        }
        fn data_locations(&self, data_dir: &Path) -> doppel_core::DataLocations {
            let physical = self.log.lock().unwrap().physical_data.clone();
            doppel_core::DataLocations {
                logical: data_dir.to_path_buf(),
                physical: physical.unwrap_or_else(|| data_dir.to_path_buf()),
                elsewhere: Vec::new(),
            }
        }
        fn build(
            &self,
            instance: &Instance,
            options: &BuildOptions,
            progress: ProgressFn<'_>,
        ) -> CoreResult<BuildOutcome> {
            let mut log = self.log.lock().unwrap();
            log.events.push(format!("build {}", instance.name));
            log.builds_lock_held.push(options.lock_held);
            if log.fail_builds {
                return Err(Error::Platform("build failed on purpose".into()));
            }
            drop(log);
            progress(BuildStep::Validate);
            let base = options.base.clone().unwrap();
            let app_path = self.dest.join(format!("{}.app", instance.name));
            fs::create_dir_all(app_path.join("Contents")).unwrap();
            fs::write(app_path.join("Contents/marker"), &instance.name).unwrap();
            progress(BuildStep::Done);
            Ok(BuildOutcome {
                app_path,
                built_from_version: self
                    .strategy()
                    .needs_rebuild_on_update()
                    .then_some(base.version),
                warnings: vec!["fake warning".to_owned()],
            })
        }
        fn lock_instance(
            &self,
            instance: &Instance,
        ) -> CoreResult<Box<dyn doppel_core::InstanceLock>> {
            let mut log = self.log.lock().unwrap();
            if log.locked.contains(&instance.id) {
                return Err(Error::Platform(format!(
                    "{} is already being built by another Doppel process",
                    instance.name
                )));
            }
            log.locked.push(instance.id);
            log.lock_events.push(format!("lock {}", instance.name));
            Ok(Box::new(FakeLock {
                log: self.log.clone(),
                id: instance.id,
                name: instance.name.clone(),
            }))
        }
        fn delete(&self, instance: &Instance, keep_data: bool) -> CoreResult<Vec<String>> {
            self.log
                .lock()
                .unwrap()
                .events
                .push(format!("delete {} keep_data={keep_data}", instance.name));
            let _ = fs::remove_dir_all(&instance.app_path);
            Ok(self.log.lock().unwrap().delete_warnings.clone())
        }
        fn remove_adoption_source(&self, source: &Path, bundle_id: &str) -> CoreResult<()> {
            self.log
                .lock()
                .unwrap()
                .events
                .push(format!("remove adoption source {bundle_id}"));
            let _ = fs::remove_dir_all(source);
            Ok(())
        }
        fn is_running(&self, instance: &Instance) -> CoreResult<bool> {
            let hook = self.log.lock().unwrap().on_poll.take();
            if let Some(hook) = hook {
                (hook.0)();
            }
            let mut log = self.log.lock().unwrap();
            if log.running_polls > 0 {
                log.running_polls -= 1;
                return Ok(true);
            }
            Ok(log.running.contains(&instance.app_path))
        }
        fn quit(&self, instance: &Instance, _mode: QuitMode) -> CoreResult<()> {
            self.log
                .lock()
                .unwrap()
                .events
                .push(format!("quit {}", instance.name));
            Ok(())
        }
        fn launch(&self, instance: &Instance) -> CoreResult<()> {
            self.log
                .lock()
                .unwrap()
                .events
                .push(format!("launch {}", instance.name));
            Ok(())
        }
        fn open_link(&self, instance: &Instance, link: &doppel_core::LoginLink) -> CoreResult<()> {
            let event = format!("link {} {}", instance.name, link.reveal());
            self.log.lock().unwrap().events.push(event);
            Ok(())
        }
        fn launch_skipping_update_check(&self, instance: &Instance) -> CoreResult<()> {
            self.log
                .lock()
                .unwrap()
                .events
                .push(format!("launch {} (skip update check)", instance.name));
            Ok(())
        }
        fn signing_identities(&self) -> CoreResult<Vec<SigningIdentity>> {
            Ok(Vec::new())
        }
        fn local_signing_status(&self) -> CoreResult<LocalSigningStatus> {
            Ok(self
                .log
                .lock()
                .unwrap()
                .local_signing
                .clone()
                .unwrap_or(LocalSigningStatus::Missing))
        }
        fn setup_local_signing(
            &self,
            options: &LocalSigningSetup,
        ) -> CoreResult<LocalSigningOutcome> {
            let mut log = self.log.lock().unwrap();
            let current = log
                .local_signing
                .clone()
                .unwrap_or(LocalSigningStatus::Missing);
            let ready = |sha1: &str| LocalSigningStatus::Present {
                sha1: sha1.to_owned(),
                expires: Some("2046-12-02".to_owned()),
            };
            let (action, status) = match current {
                LocalSigningStatus::Missing => {
                    log.events.push("create signing".to_owned());
                    (LocalSigningAction::Created, ready(&"AB".repeat(20)))
                }
                LocalSigningStatus::Untrusted { sha1 } => {
                    log.events.push("repair signing".to_owned());
                    (LocalSigningAction::TrustRepaired, ready(&sha1))
                }
                LocalSigningStatus::Expiring { .. } if options.renew => {
                    log.events.push("renew signing".to_owned());
                    (LocalSigningAction::Renewed, ready(&"CD".repeat(20)))
                }
                other => (LocalSigningAction::AlreadyReady, other),
            };
            log.local_signing = Some(status.clone());
            Ok(LocalSigningOutcome { action, status })
        }
    }

    pub struct Env {
        pub dir: tempfile::TempDir,
        pub ctx: Context,
        pub log: Arc<Mutex<Log>>,
    }

    impl Env {
        pub fn new() -> Self {
            Self::with_base(Some("2.0.0"))
        }

        pub fn with_base(base: Option<&str>) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().canonicalize().unwrap();
            let apps = root.join("apps");
            fs::create_dir_all(&apps).unwrap();
            let log = Arc::new(Mutex::new(Log::default()));
            let base = base.map(|v| Version::parse(v).unwrap());
            let factory: PlatformFactory = {
                let log = log.clone();
                Arc::new(move |dest: &Path| {
                    Ok(Box::new(Fake {
                        dest: dest.to_path_buf(),
                        base: base.clone(),
                        log: log.clone(),
                    }) as Box<dyn Platform>)
                })
            };
            log.lock().unwrap().probe = Some(Store::in_dir(root.join("home")));
            let ctx = Context::new(
                Store::in_dir(root.join("home")),
                apps,
                root.join("data"),
                factory,
            )
            .unwrap();
            Self { dir, ctx, log }
        }

        pub fn events(&self) -> Vec<String> {
            self.log.lock().unwrap().events.clone()
        }

        /// Moves the app of `instance` into `<root>/elsewhere/` (like an app adopted in another folder), so
        /// that it no longer lives in the configured apps folder. Returns the new folder.
        pub fn move_app_elsewhere(&self, instance: &Instance) -> PathBuf {
            let elsewhere = self.dir.path().canonicalize().unwrap().join("elsewhere");
            fs::create_dir_all(&elsewhere).unwrap();
            let target = elsewhere.join(instance.app_path.file_name().unwrap());
            fs::rename(&instance.app_path, &target).unwrap();
            self.ctx
                .store
                .update(instance.id, |i| {
                    i.app_path = target.clone();
                    Ok(())
                })
                .unwrap();
            elsewhere
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::Env;
    use super::*;

    #[test]
    fn a_shortcut_build_records_the_package_family_and_no_version_or_path() {
        use super::create::{CreateRequest, create};
        let env = Env::new();
        env.log.lock().unwrap().package_family = Some("Claude_x".to_owned());
        let request = CreateRequest {
            name: "Work".to_owned(),
            icon: doppel_core::IconSpec::default(),
            update_check: None,
            claude_config_dir: None,
            launch: false,
        };
        let made = create(&env.ctx, request, &mut |_| {}).unwrap().instance;
        assert_eq!(made.built_from_version, None);
        let newer = doppel_core::Version::parse("99.0.0").unwrap();
        assert!(!made.should_prompt_update(&newer), "never outdated");
        let settings = env.ctx.settings().unwrap();
        assert_eq!(settings.resolved_base_app_path, None);
        assert_eq!(settings.base_package_family.as_deref(), Some("Claude_x"));
    }

    #[test]
    fn a_build_and_the_store_update_happen_under_one_lock() {
        use super::create::{CreateRequest, create};
        let env = Env::new();
        create(
            &env.ctx,
            CreateRequest {
                name: "Work".to_owned(),
                icon: doppel_core::IconSpec::default(),
                update_check: None,
                claude_config_dir: None,
                launch: false,
            },
            &mut |_| {},
        )
        .unwrap();
        let log = env.log.lock().unwrap();
        // The build was told the caller holds the lock (it must not take it again), and the lock was only
        // released after the store had recorded the version the build produced.
        assert_eq!(log.builds_lock_held, [true]);
        assert_eq!(
            log.lock_events,
            [
                "lock Work".to_owned(),
                "unlock Work in_store=true built_from=Some(\"2.0.0\")".to_owned()
            ]
        );
    }

    #[test]
    fn a_build_fails_fast_while_the_instance_is_locked() {
        use super::create::{CreateRequest, create};
        let env = Env::new();
        let request = || CreateRequest {
            name: "Work".to_owned(),
            icon: doppel_core::IconSpec::default(),
            update_check: None,
            claude_config_dir: None,
            launch: false,
        };
        create(&env.ctx, request(), &mut |_| {}).unwrap();
        let work = env.ctx.store.find("work").unwrap();
        let held = env.ctx.platform().lock_instance(&work).unwrap();
        let err = build_instance(&env.ctx, env.ctx.platform(), &work, &mut |_| {})
            .unwrap_err()
            .to_string();
        assert!(err.contains("already being built"), "{err}");
        drop(held);
        build_instance(&env.ctx, env.ctx.platform(), &work, &mut |_| {}).unwrap();
    }

    fn made(env: &Env, name: &str) -> Instance {
        use super::create::{CreateRequest, create};
        let request = CreateRequest {
            name: name.to_owned(),
            icon: doppel_core::IconSpec::default(),
            update_check: None,
            claude_config_dir: None,
            launch: false,
        };
        create(&env.ctx, request, &mut |_| {}).unwrap().instance
    }

    #[test]
    fn a_build_after_a_delete_builds_nothing() {
        let env = Env::new();
        let snapshot = made(&env, "Work");
        // Another process deleted it after this one had loaded the instance and before it took the lock.
        super::delete::delete(&env.ctx, "work", false).unwrap();
        env.log.lock().unwrap().events.clear();

        let err = build_instance(&env.ctx, env.ctx.platform(), &snapshot, &mut |_| {})
            .unwrap_err()
            .to_string();
        assert!(err.contains("was deleted"), "{err}");
        assert!(
            !env.events().iter().any(|e| e.starts_with("build")),
            "{:?}",
            env.events()
        );
        assert!(!snapshot.app_path.exists(), "no app was installed");
        assert!(env.ctx.store.list().unwrap().is_empty());
    }

    #[test]
    fn a_build_uses_the_entry_the_store_holds_once_the_lock_is_taken() {
        let env = Env::new();
        let snapshot = made(&env, "Work");
        // Meanwhile another edit changed the name and the config folder.
        let elsewhere = env.dir.path().join("cfg");
        env.ctx
            .store
            .update(snapshot.id, |i| {
                i.name = "Office".to_owned();
                i.claude_config_dir = Some(elsewhere.clone());
                Ok(())
            })
            .unwrap();
        let (built, _) =
            build_instance(&env.ctx, env.ctx.platform(), &snapshot, &mut |_| {}).unwrap();
        assert_eq!(built.name, "Office");
        assert_eq!(env.events().last().unwrap(), "build Office");
        assert_eq!(built.app_path, env.ctx.apps_dir.join("Office.app"));
    }

    #[test]
    fn a_build_of_an_instance_that_moved_to_another_folder_is_refused() {
        let env = Env::new();
        let snapshot = made(&env, "Work");
        env.move_app_elsewhere(&snapshot);
        env.log.lock().unwrap().events.clear();
        let err = build_instance(&env.ctx, env.ctx.platform(), &snapshot, &mut |_| {})
            .unwrap_err()
            .to_string();
        assert!(err.contains("was moved"), "{err}");
        assert!(env.events().is_empty(), "{:?}", env.events());
    }

    #[test]
    fn paths_are_expanded_and_made_absolute() {
        let home = std::env::var(HOME_ENV).unwrap();
        assert_eq!(
            expand_path(Path::new("~/x")).unwrap(),
            Path::new(&home).join("x")
        );
        let absolute = std::env::temp_dir().join("b");
        assert_eq!(expand_path(&absolute).unwrap(), absolute);
        assert!(expand_path(Path::new("rel")).unwrap().is_absolute());
    }
}
