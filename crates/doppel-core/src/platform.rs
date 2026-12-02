//! The [`Platform`] trait: everything an operating-system backend must provide.
//!
//! `doppel-core` defines the contract; `doppel-platform` implements it (macOS today, Windows and Linux
//! later). The CLI, the launcher and the app only talk to this trait.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::model::{Instance, SigningChoice};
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
    /// Version of the base app it was built from; store it as `built_from_version`.
    pub built_from_version: Version,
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

    /// Asks the instance to quit.
    fn quit(&self, instance: &Instance) -> Result<()>;

    /// Opens the instance.
    fn launch(&self, instance: &Instance) -> Result<()>;

    /// Opens the instance and asks its launcher not to offer the update prompt for this one launch (the
    /// environment variable `DOPPEL_SKIP_UPDATE_CHECK=1`). Used after an update the user accepted has failed, so
    /// the same prompt does not come straight back. Backends that cannot pass an environment just open it.
    fn launch_skipping_update_check(&self, instance: &Instance) -> Result<()> {
        self.launch(instance)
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
            for step in BuildStep::ALL {
                progress(step);
            }
            Ok(BuildOutcome {
                app_path: instance.app_path.clone(),
                built_from_version: Version::parse("1.0.0")?,
                warnings: Vec::new(),
            })
        }
        fn delete(&self, _: &Instance, _: bool) -> Result<Vec<String>> {
            Ok(Vec::new())
        }
        fn is_running(&self, _: &Instance) -> Result<bool> {
            Ok(false)
        }
        fn quit(&self, _: &Instance) -> Result<()> {
            Ok(())
        }
        fn launch(&self, _: &Instance) -> Result<()> {
            Ok(())
        }
        fn signing_identities(&self) -> Result<Vec<SigningIdentity>> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn platform_is_object_safe_and_reports_progress() {
        use crate::model::{IconSpec, Instance};
        let platform: Box<dyn Platform> = Box::new(Fake);
        let instance = Instance {
            id: uuid::Uuid::new_v4(),
            slug: "x".into(),
            name: "X".into(),
            bundle_id: "b".into(),
            app_path: "X.app".into(),
            data_dir: "d".into(),
            icon: IconSpec::default(),
            update_check: true,
            skipped_version: None,
            built_from_version: None,
            claude_config_dir: None,
            created_at: chrono::Utc::now(),
        };
        let mut seen = Vec::new();
        let outcome = platform
            .build(&instance, &BuildOptions::default(), &mut |s| seen.push(s))
            .unwrap();
        assert_eq!(seen, BuildStep::ALL);
        assert_eq!(outcome.built_from_version.as_str(), "1.0.0");
        assert!(matches!(
            platform.discover_base(),
            Err(crate::Error::BaseAppNotFound)
        ));
    }
}
