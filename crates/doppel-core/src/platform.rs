//! The [`Platform`] trait: everything an operating-system backend must provide.
//!
//! `doppel-core` defines the contract; `doppel-platform` implements it (macOS today, Windows and Linux
//! later). The CLI, the launcher and the app only talk to this trait.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::login_link::LoginLink;
use crate::model::{DataLayout, IconSpec, Instance, SigningChoice};
use crate::paths;
use crate::version::Version;

/// How a backend materializes an instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstanceStrategy {
    /// A full copy of the app bundle with its own identity and signature (macOS).
    BundleCopy,
    /// A shortcut that launches the shared installation with another data dir (Windows, Linux).
    Shortcut,
}

impl InstanceStrategy {
    /// The steps a build of this strategy goes through, in execution order.
    #[must_use]
    pub fn steps(self) -> &'static [BuildStep] {
        match self {
            Self::BundleCopy => &BuildStep::ALL,
            Self::Shortcut => &[
                BuildStep::Validate,
                BuildStep::Wrap,
                BuildStep::Icon,
                BuildStep::Swap,
                BuildStep::Register,
                BuildStep::Done,
            ],
        }
    }

    /// Whether instances are copies that must be rebuilt when the official app updates.
    ///
    /// When false, instances follow the official app automatically and the UI hides the
    /// "check for updates on open" toggle.
    #[must_use]
    pub fn needs_rebuild_on_update(self) -> bool {
        matches!(self, Self::BundleCopy)
    }

    /// Whether instances are signed by Doppel (so the signing settings apply).
    #[must_use]
    pub fn signs_instances(self) -> bool {
        matches!(self, Self::BundleCopy)
    }
}

/// The official Claude app that instances are built from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaseApp {
    /// Where the official app lives.
    pub path: PathBuf,
    /// Its version (`CFBundleShortVersionString` on macOS).
    pub version: Version,
    /// The package family the app belongs to, when it is a packaged app (MSIX on Windows).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package_family: Option<String>,
}

/// The steps of [`Platform::build`], in the order they run. The GUI shows them as a progress bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildStep {
    /// Check that the base app exists, the instance is closed and limits are respected.
    Validate,
    /// Copy the base app (APFS clone on macOS) to a temporary location.
    Copy,
    /// Install the launcher as the main executable.
    Wrap,
    /// Edit the Info.plist (identifier, display name, instance id).
    Plist,
    /// Render and install the icon.
    Icon,
    /// Sign the app.
    Sign,
    /// Verify the signature and the designated requirement.
    Verify,
    /// Atomically replace the previous app with the new one.
    Swap,
    /// Register the app with the system (Launch Services, Dock).
    Register,
    /// Finished successfully.
    Done,
}

impl BuildStep {
    /// Every step, in execution order.
    pub const ALL: [BuildStep; 10] = [
        Self::Validate,
        Self::Copy,
        Self::Wrap,
        Self::Plist,
        Self::Icon,
        Self::Sign,
        Self::Verify,
        Self::Swap,
        Self::Register,
        Self::Done,
    ];

    /// Zero-based position of the step in [`BuildStep::ALL`].
    #[must_use]
    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|step| *step == self)
            .expect("every step is listed in ALL")
    }

    /// Fraction of the build completed when this step *starts*, from `0.0` to `1.0` (`Done` is `1.0`).
    #[must_use]
    pub fn fraction(self) -> f32 {
        self.index() as f32 / (Self::ALL.len() - 1) as f32
    }

    /// Short English label for the step.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Validate => "Validating",
            Self::Copy => "Copying the app",
            Self::Wrap => "Installing the launcher",
            Self::Plist => "Updating Info.plist",
            Self::Icon => "Rendering the icon",
            Self::Sign => "Signing",
            Self::Verify => "Verifying the signature",
            Self::Swap => "Replacing the old app",
            Self::Register => "Registering the app",
            Self::Done => "Done",
        }
    }

    /// Like [`BuildStep::fraction`], counting only the [steps of `strategy`](InstanceStrategy::steps). A step the
    /// strategy does not have counts as the next one it does.
    #[must_use]
    pub fn fraction_in(self, strategy: InstanceStrategy) -> f32 {
        let steps = strategy.steps();
        let done = steps.iter().filter(|step| **step < self).count();
        done as f32 / (steps.len() - 1) as f32
    }

    /// Like [`BuildStep::label`], in the terms of `strategy` (a shortcut is not an app copy).
    #[must_use]
    pub fn label_for(self, strategy: InstanceStrategy) -> &'static str {
        match (strategy, self) {
            (InstanceStrategy::Shortcut, Self::Swap) => "Creating the shortcut",
            (InstanceStrategy::Shortcut, Self::Register) => "Registering the shortcut",
            _ => self.label(),
        }
    }
}

/// Progress callback of [`Platform::build`]; called once when each [`BuildStep`] starts.
pub type ProgressFn<'a> = &'a mut dyn FnMut(BuildStep);

/// Options of [`Platform::build`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BuildOptions {
    /// Base app to copy; `None` means [`Platform::discover_base`].
    pub base: Option<BaseApp>,
    /// Identity used to sign the instance.
    pub signing: SigningChoice,
    /// Quit the instance if it is running instead of failing.
    pub quit_if_running: bool,
    /// Set when the build adopts a hand-made copy: the app being adopted. Only this app (besides the instance's
    /// own previous build) may be replaced when the new app lands on an existing file name.
    pub adoption_source: Option<PathBuf>,
    /// Set when the caller already holds [`Platform::lock_instance`] for this instance (and keeps it until it has
    /// recorded the result). The build then does not take the lock itself, which would fail against its own
    /// caller. Setting it without holding the lock removes the protection against a concurrent build or delete.
    pub lock_held: bool,
}

/// What a successful [`Platform::build`] produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildOutcome {
    /// Where the finished app is.
    pub app_path: PathBuf,
    /// Version of the base app it was built from; store it as `built_from_version`. `None` when the instance
    /// follows the official app by itself ([`InstanceStrategy::Shortcut`]), so it can never be outdated.
    pub built_from_version: Option<Version>,
    /// Non-fatal problems the caller should show, such as an ad-hoc signature (privacy permissions
    /// will not persist) or a failed Dock refresh. Empty on a clean build.
    pub warnings: Vec<String>,
}

/// A code-signing identity available on this machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SigningIdentity {
    /// Display name of the certificate.
    pub name: String,
    /// SHA-1 fingerprint (uppercase hex), a stable way to select it.
    pub sha1: String,
}

/// State of the self-signed "Doppel Local Signing" certificate on this machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LocalSigningStatus {
    /// There is no such certificate: the setup has not run (or the certificate was deleted).
    Missing,
    /// The certificate and its key are in the keychain and valid for code signing.
    Present {
        /// SHA-1 of the certificate (uppercase hex).
        sha1: String,
        /// Expiry date, `YYYY-MM-DD`, when it could be read.
        expires: Option<String>,
    },
    /// The certificate exists but macOS does not trust it for code signing, so it cannot be used. Running the
    /// setup again adds the trust without changing the certificate.
    Untrusted {
        /// SHA-1 of the certificate (uppercase hex).
        sha1: String,
    },
    /// The certificate is close to its end of validity, or already past it.
    Expiring {
        /// SHA-1 of the certificate (uppercase hex).
        sha1: String,
        /// Expiry date, `YYYY-MM-DD`.
        expires: Option<String>,
        /// Days left; zero or negative when it has already expired.
        days_left: i64,
    },
}

impl LocalSigningStatus {
    /// Whether instances can be signed with the certificate right now.
    #[must_use]
    pub fn is_usable(&self) -> bool {
        match self {
            Self::Present { .. } => true,
            Self::Expiring { days_left, .. } => *days_left > 0,
            Self::Missing | Self::Untrusted { .. } => false,
        }
    }

    /// SHA-1 of the certificate, when there is one.
    #[must_use]
    pub fn sha1(&self) -> Option<&str> {
        match self {
            Self::Missing => None,
            Self::Present { sha1, .. } | Self::Untrusted { sha1 } | Self::Expiring { sha1, .. } => {
                Some(sha1)
            }
        }
    }
}

/// Options of [`Platform::setup_local_signing`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LocalSigningSetup {
    /// Replace an existing certificate that is about to expire (or has expired) with a new one. Everything
    /// signed with the old certificate gets a different designated requirement, so privacy permissions have to
    /// be granted again. Without this flag an existing certificate is never replaced.
    pub renew: bool,
}

/// What [`Platform::setup_local_signing`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalSigningAction {
    /// A new certificate was created, imported and trusted.
    Created,
    /// The certificate was already there; only the trust for code signing was added again.
    TrustRepaired,
    /// An expiring certificate was replaced by a new one.
    Renewed,
    /// Nothing to do: the certificate is already usable.
    AlreadyReady,
}

/// Result of [`Platform::setup_local_signing`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalSigningOutcome {
    /// What was done.
    pub action: LocalSigningAction,
    /// State after the setup.
    pub status: LocalSigningStatus,
}

/// Bundle id of the official app, which identifies it to [`Platform::is_running`] and [`Platform::quit`].
const OFFICIAL_BUNDLE_ID: &str = "com.anthropic.claudefordesktop";

/// How [`Platform::quit`] closes an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum QuitMode {
    /// Ask it to close, like the user would.
    #[default]
    Ask,
    /// End it even if it does not answer. Unsaved work is lost, so only after the user confirmed.
    Force,
}

/// How signing in to an instance gets the `claude://` callback to the right app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginMode {
    /// Every other running Claude is quit first, so only the instance can take the callback (macOS).
    QuitOthers,
    /// Nothing is quit: the user signs in inside the instance with an e-mail code, or pastes the callback link
    /// (Windows, where the link always reaches the official app).
    PasteLink,
}

/// Whether what an instance owns on disk is in working order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstanceHealth {
    /// Nothing is wrong.
    Healthy,
    /// There is no app (or shortcut) at the registered path.
    MissingApp,
    /// There is one, but it cannot work; the text says why.
    Broken(String),
}

/// Where the data of an instance is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataLocations {
    /// The data directory as it is recorded and passed to the app.
    pub logical: PathBuf,
    /// The folder that really holds the files. It differs from `logical` when the system redirects the writes of
    /// a packaged app (Windows).
    pub physical: PathBuf,
    /// Other copies, which the app does not use as it is installed now.
    pub elsewhere: Vec<PathBuf>,
}

impl DataLocations {
    /// Whether there is anything at any place.
    #[must_use]
    pub fn exists(&self) -> bool {
        [&self.logical, &self.physical]
            .into_iter()
            .chain(&self.elsewhere)
            .any(|path| path.symlink_metadata().is_ok())
    }

    /// Whether there is a folder that the app would use. Links are followed: one into nowhere does not count.
    #[must_use]
    pub fn is_usable(&self) -> bool {
        self.physical.is_dir() || self.logical.is_dir()
    }

    /// Whether the files are not where the recorded path says.
    #[must_use]
    pub fn is_redirected(&self) -> bool {
        !paths::same_dir(&self.logical, &self.physical)
    }
}

/// A stand-in [`Instance`] for the official app, so a backend can be asked about it like about any instance.
fn official_stub(base: &BaseApp) -> Instance {
    Instance {
        id: uuid::Uuid::nil(),
        slug: "official".to_owned(),
        name: crate::slug::OFFICIAL_APP_NAME.to_owned(),
        bundle_id: OFFICIAL_BUNDLE_ID.to_owned(),
        app_path: base.path.clone(),
        data_dir: PathBuf::new(),
        icon: IconSpec::default(),
        update_check: false,
        skipped_version: None,
        built_from_version: None,
        claude_config_dir: None,
        created_at: chrono::Utc::now(),
    }
}

/// The exclusive, per-instance lock of [`Platform::lock_instance`]; released when dropped.
pub trait InstanceLock: Send {}

/// The lock of a backend that has nothing to serialize.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoLock;

impl InstanceLock for NoLock {}

/// An operating-system backend.
///
/// Implementations must not touch the [`Store`](crate::Store): they only act on the machine and report
/// back, and the caller records the result.
pub trait Platform: Send + Sync {
    /// How this backend creates instances.
    fn strategy(&self) -> InstanceStrategy;

    /// Finds the official Claude app, ignoring any app that is itself an instance.
    ///
    /// Returns [`Error::BaseAppNotFound`](crate::Error::BaseAppNotFound) when it is not installed.
    fn discover_base(&self) -> Result<BaseApp>;

    /// Reads the version of the official app currently installed (fast; used by the launcher).
    fn base_version(&self) -> Result<Version>;

    /// Checks that `path` is the official Claude app (not an instance) and reads its version, for a path the user
    /// picked. The default says the backend does not take one.
    fn validate_base(&self, _path: &Path) -> Result<BaseApp> {
        Err(crate::Error::Unsupported(
            "choosing the Claude app by its path".to_owned(),
        ))
    }

    /// The file that holds the icon of the official app, from which instance icons are rendered.
    fn base_icon(&self, _base: &BaseApp) -> Result<PathBuf> {
        Err(crate::Error::Unsupported(
            "reading the icon of the Claude app".to_owned(),
        ))
    }

    /// Where the app of an instance called `name` is built when instance apps go to `apps_dir`. Default:
    /// `<apps_dir>/<name>.app`.
    fn app_path_for(&self, apps_dir: &Path, name: &str) -> PathBuf {
        apps_dir.join(format!("{name}.app"))
    }

    /// Where the data directories of new instances go, given the per-user application data folder. Default:
    /// `<data_root>/Claude-<slug>`.
    fn data_layout(&self, data_root: &Path) -> DataLayout {
        DataLayout::new(data_root)
    }

    /// Where the data recorded at `data_dir` is. Default: exactly there.
    fn data_locations(&self, data_dir: &Path) -> DataLocations {
        DataLocations {
            logical: data_dir.to_path_buf(),
            physical: data_dir.to_path_buf(),
            elsewhere: Vec::new(),
        }
    }

    /// Checks what `instance` owns on disk. Quick and read-only. The default only tells whether something is at
    /// the registered path.
    fn health(&self, instance: &Instance) -> Result<InstanceHealth> {
        Ok(if instance.app_path.exists() {
            InstanceHealth::Healthy
        } else {
            InstanceHealth::MissingApp
        })
    }

    /// Builds (or rebuilds) `instance`, reporting each step through `progress`.
    ///
    /// On failure the previous version of the instance must be left intact.
    fn build(
        &self,
        instance: &Instance,
        options: &BuildOptions,
        progress: ProgressFn<'_>,
    ) -> Result<BuildOutcome>;

    /// Takes the exclusive lock that serializes the operations that replace or remove what `instance` owns on
    /// disk across processes (the GUI, the CLI, a launcher-spawned rebuild): a build, and a delete. It does not
    /// wait: when another process holds it, this fails at once with a clear error ("already being built").
    ///
    /// Callers that also record the result in the [`Store`](crate::Store) take it around both steps and, for a
    /// build, pass [`BuildOptions::lock_held`] so the build does not take it again. [`Platform::build`] takes the
    /// lock itself when it is not set; [`Platform::delete`] never does. Backends with nothing to serialize
    /// return a no-op guard (the default).
    fn lock_instance(&self, _instance: &Instance) -> Result<Box<dyn InstanceLock>> {
        Ok(Box::new(NoLock))
    }

    /// Removes the instance app and, unless `keep_data` is true, its data directory. The caller holds
    /// [`Platform::lock_instance`].
    ///
    /// Only an app that is this instance's own (built for its id) is removed. The registered path can hold
    /// something else by now (the app was moved and another instance or a hand-made copy took its place): that
    /// is left alone, and the returned warnings say so; the rest of the delete goes on. Returns those warnings.
    fn delete(&self, instance: &Instance, keep_data: bool) -> Result<Vec<String>>;

    /// Removes the app of `old` after the same instance was built again as `new` at another path (a rename). The
    /// data directory, which both share, is never touched, and neither is anything else `new` still uses.
    /// Does nothing when both paths are the very same app, as after a rename that only changes the letter case on
    /// a case-insensitive volume: there the old path *is* the new app. Returns warnings like [`Platform::delete`].
    ///
    /// The default deletes `old` keeping its data.
    fn remove_superseded(&self, old: &Instance, new: &Instance) -> Result<Vec<String>> {
        if paths::same_app(&old.app_path, &new.app_path) {
            return Ok(Vec::new());
        }
        self.delete(old, true)
    }

    /// Moves the hand-made copy `source` that an adoption replaced under a new name to the Trash. This is the one
    /// removal that does not go by an instance id, because a legacy copy has none: the backend only accepts a
    /// Claude-family copy with exactly this `bundle_id` that Doppel did not build, and the caller must have
    /// checked that `source` is still the very folder the user selected. Not running and absent are handled by the
    /// backend (absent is fine).
    fn remove_adoption_source(&self, _source: &Path, _bundle_id: &str) -> Result<()> {
        Err(crate::Error::Unsupported(
            "adopting hand-made copies is only available on macOS".to_owned(),
        ))
    }

    /// Whether the instance is currently running.
    fn is_running(&self, instance: &Instance) -> Result<bool>;

    /// Quits the instance. A backend that cannot do it in `mode` returns
    /// [`Error::Unsupported`](crate::Error::Unsupported).
    fn quit(&self, instance: &Instance, mode: QuitMode) -> Result<()>;

    /// Whether the official Claude app itself is running.
    fn is_official_running(&self, base: &BaseApp) -> Result<bool> {
        self.is_running(&official_stub(base))
    }

    /// Asks the official Claude app to quit.
    fn quit_official(&self, base: &BaseApp) -> Result<()> {
        self.quit(&official_stub(base), QuitMode::Ask)
    }

    /// Whether the official app at `base` runs, and only that one: the app Doppel shows and builds from.
    /// [`Platform::is_official_running`] counts any official app (on Windows, either edition). Sign-in uses that one
    /// where it quits the other apps first (macOS, which has a single official app); on Windows it quits nothing.
    /// Where there is only one official app, both are the same.
    fn is_base_running(&self, base: &BaseApp) -> Result<bool> {
        self.is_official_running(base)
    }

    /// Asks the official app at `base` to quit, and only that one (see [`Platform::is_base_running`]).
    fn quit_base(&self, base: &BaseApp) -> Result<()> {
        self.quit_official(base)
    }

    /// Opens the official Claude app the way the user would, on its own profile: no data folder, no arguments,
    /// nothing written. When it is already running, the system brings it to the front instead. The default says
    /// the backend cannot do it.
    fn launch_official(&self, _base: &BaseApp) -> Result<()> {
        Err(crate::Error::Unsupported(
            "opening the official Claude app".to_owned(),
        ))
    }

    /// How signing in to an instance works here.
    fn login_mode(&self) -> LoginMode {
        LoginMode::QuitOthers
    }

    /// Opens the instance.
    fn launch(&self, instance: &Instance) -> Result<()>;

    /// Opens the instance and asks its launcher not to offer the update prompt for this one launch (the
    /// environment variable `DOPPEL_SKIP_UPDATE_CHECK=1`). Used after an update the user accepted has failed, so
    /// the same prompt does not come straight back. Backends that cannot pass an environment just open it.
    fn launch_skipping_update_check(&self, instance: &Instance) -> Result<()> {
        self.launch(instance)
    }

    /// Hands a sign-in link to an instance, opening it if needed (see [`LoginMode::PasteLink`]).
    fn open_link(&self, _instance: &Instance, _link: &LoginLink) -> Result<()> {
        Err(crate::Error::Unsupported(
            "pasting a sign-in link on this system".to_owned(),
        ))
    }

    /// Lists the code-signing identities usable for [`SigningChoice::Identity`].
    fn signing_identities(&self) -> Result<Vec<SigningIdentity>>;

    /// Reports the state of the self-signed "Doppel Local Signing" certificate. Read-only.
    fn local_signing_status(&self) -> Result<LocalSigningStatus> {
        Err(crate::Error::Unsupported(
            "the local signing certificate is only used on macOS".to_owned(),
        ))
    }

    /// Creates the "Doppel Local Signing" certificate (or repairs its trust). It is explicit and user-initiated:
    /// nothing in Doppel calls it in the background. macOS asks for the user's password once.
    fn setup_local_signing(&self, _options: &LocalSigningSetup) -> Result<LocalSigningOutcome> {
        Err(crate::Error::Unsupported(
            "the local signing certificate is only used on macOS".to_owned(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_listed_in_execution_order() {
        let names: Vec<_> = BuildStep::ALL.iter().map(|s| s.label()).collect();
        assert_eq!(names.len(), 10);
        assert!(BuildStep::ALL.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(BuildStep::Validate.index(), 0);
        assert_eq!(BuildStep::Done.index(), 9);
    }

    #[test]
    fn fraction_goes_from_zero_to_one() {
        assert!((BuildStep::Validate.fraction() - 0.0).abs() < f32::EPSILON);
        assert!((BuildStep::Done.fraction() - 1.0).abs() < f32::EPSILON);
        assert!(BuildStep::Sign.fraction() < BuildStep::Swap.fraction());
    }

    #[test]
    fn strategy_capabilities() {
        assert!(InstanceStrategy::BundleCopy.needs_rebuild_on_update());
        assert!(!InstanceStrategy::Shortcut.needs_rebuild_on_update());
        assert!(!InstanceStrategy::Shortcut.signs_instances());
    }

    #[test]
    fn steps_serialize_as_snake_case() {
        assert_eq!(
            serde_json::to_string(&BuildStep::Validate).unwrap(),
            "\"validate\""
        );
        assert_eq!(
            serde_json::to_string(&InstanceStrategy::BundleCopy).unwrap(),
            "\"bundle_copy\""
        );
    }

    /// A backend that only records the steps, to check that the trait is usable as an object.
    struct Fake;

    impl Platform for Fake {
        fn strategy(&self) -> InstanceStrategy {
            InstanceStrategy::Shortcut
        }
        fn discover_base(&self) -> Result<BaseApp> {
            Err(crate::Error::BaseAppNotFound)
        }
        fn base_version(&self) -> Result<Version> {
            Version::parse("1.0.0")
        }
        fn build(
            &self,
            instance: &Instance,
            _options: &BuildOptions,
            progress: ProgressFn<'_>,
        ) -> Result<BuildOutcome> {
            for step in self.strategy().steps() {
                progress(*step);
            }
            Ok(BuildOutcome {
                app_path: instance.app_path.clone(),
                built_from_version: None,
                warnings: Vec::new(),
            })
        }
        fn delete(&self, instance: &Instance, keep_data: bool) -> Result<Vec<String>> {
            Ok(vec![format!("deleted {} {keep_data}", instance.name)])
        }
        fn is_running(&self, instance: &Instance) -> Result<bool> {
            Ok(instance.bundle_id == OFFICIAL_BUNDLE_ID)
        }
        fn quit(&self, _: &Instance, _: QuitMode) -> Result<()> {
            Ok(())
        }
        fn launch(&self, _: &Instance) -> Result<()> {
            Ok(())
        }
        fn signing_identities(&self) -> Result<Vec<SigningIdentity>> {
            Ok(Vec::new())
        }
    }

    fn instance(app_path: PathBuf) -> Instance {
        Instance {
            id: uuid::Uuid::new_v4(),
            slug: "x".into(),
            name: "X".into(),
            bundle_id: "b".into(),
            app_path,
            data_dir: "d".into(),
            icon: IconSpec::default(),
            update_check: true,
            skipped_version: None,
            built_from_version: None,
            claude_config_dir: None,
            created_at: chrono::Utc::now(),
        }
    }

    #[test]
    fn shortcut_steps_leave_out_what_only_a_copy_needs() {
        let steps = InstanceStrategy::Shortcut.steps();
        assert_eq!(
            steps,
            [
                BuildStep::Validate,
                BuildStep::Wrap,
                BuildStep::Icon,
                BuildStep::Swap,
                BuildStep::Register,
                BuildStep::Done,
            ]
        );
        assert_eq!(InstanceStrategy::BundleCopy.steps(), BuildStep::ALL);
    }

    #[test]
    fn fractions_and_labels_follow_the_strategy() {
        for strategy in [InstanceStrategy::BundleCopy, InstanceStrategy::Shortcut] {
            let fractions: Vec<f32> = strategy
                .steps()
                .iter()
                .map(|step| step.fraction_in(strategy))
                .collect();
            assert!(fractions[0].abs() < f32::EPSILON);
            assert!((fractions[fractions.len() - 1] - 1.0).abs() < f32::EPSILON);
            assert!(fractions.windows(2).all(|w| w[0] < w[1]));
        }
        for step in BuildStep::ALL {
            let copy = InstanceStrategy::BundleCopy;
            assert_eq!(step.fraction_in(copy), step.fraction());
            assert_eq!(step.label_for(copy), step.label());
        }
        for step in InstanceStrategy::Shortcut.steps() {
            let label = step.label_for(InstanceStrategy::Shortcut);
            assert!(!label.contains("app"), "{label}");
        }
    }

    #[test]
    fn the_defaults_describe_the_macos_layout() {
        let dir = tempfile::tempdir().unwrap();
        let platform: Box<dyn Platform> = Box::new(Fake);
        assert_eq!(
            platform.app_path_for(dir.path(), "Work"),
            dir.path().join("Work.app")
        );
        assert_eq!(
            platform.data_layout(dir.path()).data_dir("work"),
            dir.path().join("Claude-work")
        );
        assert_eq!(platform.login_mode(), LoginMode::QuitOthers);

        let mut made = instance(dir.path().join("X.app"));
        made.data_dir = dir.path().join("data");
        let locations = platform.data_locations(&made.data_dir);
        assert_eq!(locations.logical, made.data_dir);
        assert!(!locations.is_redirected());
        assert_eq!(platform.health(&made).unwrap(), InstanceHealth::MissingApp);
        std::fs::create_dir(&made.app_path).unwrap();
        assert_eq!(platform.health(&made).unwrap(), InstanceHealth::Healthy);
    }

    #[test]
    fn the_official_app_is_asked_about_like_an_instance() {
        let platform: Box<dyn Platform> = Box::new(Fake);
        let base = BaseApp {
            path: "Claude.app".into(),
            version: Version::parse("1.0.0").unwrap(),
            package_family: None,
        };
        assert!(platform.is_official_running(&base).unwrap());
        assert!(platform.quit_official(&base).is_ok());
        // Where there is one official app, the one at `base` is it.
        assert!(platform.is_base_running(&base).unwrap());
        assert!(platform.quit_base(&base).is_ok());
        assert!(!platform.is_running(&instance("X.app".into())).unwrap());
        // Opening it is never an instance launch in disguise: a backend says how, or refuses.
        assert!(matches!(
            platform.launch_official(&base),
            Err(crate::Error::Unsupported(_))
        ));
    }

    #[test]
    fn a_superseded_app_is_deleted_with_its_data_kept_unless_it_is_the_new_app() {
        let dir = tempfile::tempdir().unwrap();
        let platform: Box<dyn Platform> = Box::new(Fake);
        let old = instance(dir.path().join("Old.app"));
        let new = instance(dir.path().join("New.app"));
        std::fs::create_dir(&old.app_path).unwrap();
        std::fs::create_dir(&new.app_path).unwrap();
        assert_eq!(
            platform.remove_superseded(&old, &new).unwrap(),
            ["deleted X true"]
        );
        // Another spelling of the new app's own path.
        let alias = instance(dir.path().join("Old.app").join("..").join("New.app"));
        let notes = platform.remove_superseded(&alias, &new).unwrap();
        assert!(notes.is_empty());
    }

    #[test]
    fn the_package_family_of_a_base_app_is_optional_in_json() {
        let json = r#"{"path":"Claude.app","version":"1.0.0"}"#;
        let base: BaseApp = serde_json::from_str(json).unwrap();
        assert_eq!(base.package_family, None);
        assert_eq!(serde_json::to_string(&base).unwrap(), json);
    }

    #[test]
    fn platform_is_object_safe_and_reports_progress() {
        let platform: Box<dyn Platform> = Box::new(Fake);
        let instance = instance("X.app".into());
        let mut seen = Vec::new();
        let outcome = platform
            .build(&instance, &BuildOptions::default(), &mut |s| seen.push(s))
            .unwrap();
        assert_eq!(seen, InstanceStrategy::Shortcut.steps());
        assert_eq!(outcome.built_from_version, None);
        assert!(matches!(
            platform.discover_base(),
            Err(crate::Error::BaseAppNotFound)
        ));
    }
}
