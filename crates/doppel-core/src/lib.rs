//! OS-independent core of Doppel for Claude: the instance model, the store, version comparison and the
//! `Platform` trait that each operating-system backend implements.
//!
//! * [`model`]: [`Instance`], [`IconSpec`], [`Settings`], [`SigningChoice`].
//! * [`login_link`]: the sign-in link the user pastes where nothing else can deliver it.
//! * [`paths`]: comparing folders by identity (symlinks, letter case) rather than by spelling.
//! * [`slug`]: name validation, slugs and the identifiers derived from them.
//! * [`version`]: numeric comparison of dotted versions such as `7.37095.0`.
//! * [`store`]: the JSON store (`instances.json`) with schema migration, atomic writes and locking.
//! * [`platform`]: the [`Platform`] trait, [`InstanceStrategy`] and the build progress steps.
//!
//! Apart from reading file identities ([`paths`]) and the file name rules of the running system ([`slug`]), this
//! crate contains no operating-system specific code. It must stay buildable on macOS, Windows and Linux.

pub mod error;
pub mod login_link;
pub mod model;
pub mod paths;
pub mod platform;
pub mod slug;
pub mod store;
pub mod version;

pub use error::{Error, NameError, Result};
pub use login_link::LoginLink;
pub use model::{
    ColorPair, DEFAULT_MAX_INSTANCES, DataLayout, IconKind, IconSpec, Instance, KeptProfile,
    MAX_INSTANCES_CEILING, NewInstance, Placement, Rgb, Settings, SigningChoice, palette,
};
pub use platform::{
    BaseApp, BuildOptions, BuildOutcome, BuildStep, DataLocations, InstanceHealth, InstanceLock,
    InstanceStrategy, LocalSigningAction, LocalSigningOutcome, LocalSigningSetup,
    LocalSigningStatus, LoginMode, NoLock, Platform, ProgressFn, QuitMode, SigningIdentity,
};
pub use slug::{
    BUNDLE_ID_PREFIX, MAX_NAME_CHARS, OFFICIAL_APP_NAME, bundle_id_for, data_dir_for,
    is_valid_slug, slugify, unique_slug, validate_name, validate_slug,
};
pub use store::{
    HOME_ENV, SCHEMA_VERSION, STORE_FILE_NAME, Store, StoreData, default_data_root, doppel_home,
    resolve_home,
};
pub use version::{Version, compare_versions};

/// Returns the version of the Doppel workspace this crate was built from.
#[must_use]
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_not_empty() {
        assert!(!version().is_empty());
    }
}
