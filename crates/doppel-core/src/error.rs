//! The error type shared by every Doppel component that builds on `doppel-core`.

use std::path::PathBuf;

use thiserror::Error;
use uuid::Uuid;

/// Convenience alias used throughout the crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Why an instance name was rejected. See [`crate::validate_name`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum NameError {
    /// The name is empty (after trimming surrounding whitespace).
    #[error("the name must not be empty")]
    Empty,
    /// The name is longer than [`crate::MAX_NAME_CHARS`] characters.
    #[error("the name must have at most {max} characters (got {len})")]
    TooLong {
        /// Number of characters in the rejected name.
        len: usize,
        /// Maximum allowed number of characters.
        max: usize,
    },
    /// The name contains a character that cannot be part of an app file name or is unsafe in one.
    #[error("the name must not contain {0:?}")]
    ForbiddenChar(char),
    /// The name starts with a dot (it would produce a hidden app).
    #[error("the name must not start with '.'")]
    LeadingDot,
    /// The name ends with a dot, which Windows drops from file names.
    #[error("the name must not end with '.'")]
    TrailingDot,
    /// The name is one Windows reserves for a device.
    #[error("the name must not be {0:?} (Windows reserves it)")]
    DeviceName(String),
    /// The name is the name of the official app.
    #[error("the name must not be \"Claude\" (that is the official app)")]
    Reserved,
}

/// Errors returned by `doppel-core` and by [`crate::Platform`] implementations.
#[derive(Debug, Error)]
pub enum Error {
    /// A filesystem operation failed.
    #[error("I/O error on {path}: {source}")]
    Io {
        /// File or directory the operation was about.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: std::io::Error,
    },

    /// The store file is not valid JSON, or does not match the expected shape.
    #[error("cannot parse {path}: {source}")]
    Json {
        /// The store file.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: serde_json::Error,
    },

    /// The store file was written by a newer Doppel than this one.
    #[error(
        "{path} uses schema version {found}, but this version of Doppel only understands up to {supported}"
    )]
    UnsupportedSchema {
        /// The store file.
        path: PathBuf,
        /// Version found in the file.
        found: u32,
        /// Newest version this build understands.
        supported: u32,
    },

    /// Another process holds the store lock for too long.
    #[error("timed out waiting for the lock on {path}")]
    LockTimeout {
        /// The lock file.
        path: PathBuf,
    },

    /// A version string such as `7.37095.0` is malformed.
    #[error("invalid version {input:?}: {reason}")]
    InvalidVersion {
        /// The rejected input.
        input: String,
        /// Human-readable reason.
        reason: &'static str,
    },

    /// An instance name was rejected.
    #[error("invalid instance name: {0}")]
    InvalidName(#[from] NameError),

    /// A slug is empty or contains characters other than `a-z`, `0-9` and `-`.
    #[error("invalid slug {0:?}: use only lowercase ASCII letters, digits and '-'")]
    InvalidSlug(String),

    /// Another instance already uses this name (compared case-insensitively).
    #[error("an instance named {0:?} already exists")]
    DuplicateName(String),

    /// Another instance already uses this slug.
    #[error("an instance with slug {0:?} already exists")]
    DuplicateSlug(String),

    /// Another instance already uses this bundle id.
    #[error("an instance with bundle id {0:?} already exists")]
    DuplicateBundleId(String),

    /// Another instance already uses this data directory.
    #[error("an instance with data directory {0} already exists")]
    DuplicateDataDir(PathBuf),

    /// The data directory is inside another registered profile's folder, or holds one: deleting the outer folder
    /// with its data would trash the inner profile.
    #[error(
        "the data directory {data_dir} overlaps {other} (one is inside the other); every instance needs its own, separate folder"
    )]
    OverlappingDataDir {
        /// The folder that was about to be registered.
        data_dir: PathBuf,
        /// The registered folder it overlaps.
        other: PathBuf,
    },

    /// The slug, bundle id or data directory belongs to a deleted instance whose data was kept.
    #[error(
        "the {what} {value} belongs to a deleted instance whose data was kept (id {id}); restore it with `doppel restore {id}`, or drop its record with `doppel forget {id}`, first"
    )]
    KeptConflict {
        /// What clashes: `slug`, `bundle id` or `data directory`.
        what: &'static str,
        /// The clashing value.
        value: String,
        /// The id of the kept profile.
        id: Uuid,
    },

    /// A name or slug matches more than one kept profile.
    #[error(
        "{key:?} matches more than one deleted instance ({}); use the id of the one you mean (see `doppel list --kept`)",
        .ids.iter().map(Uuid::to_string).collect::<Vec<_>>().join(", ")
    )]
    AmbiguousKept {
        /// What was asked for.
        key: String,
        /// The ids of the kept profiles that match.
        ids: Vec<Uuid>,
    },

    /// The configured maximum number of instances is reached.
    #[error("the maximum number of instances ({max}) is reached")]
    MaxInstancesReached {
        /// The effective maximum.
        max: usize,
    },

    /// No instance matches the given id or key.
    #[error("no instance matches {0}")]
    NotFound(String),

    /// An update tried to change a field that never changes after creation.
    #[error("the field `{0}` of an instance cannot be changed")]
    ImmutableField(&'static str),

    /// A settings value is outside its allowed range.
    #[error("invalid setting `{field}`: {reason}")]
    InvalidSetting {
        /// Name of the setting.
        field: &'static str,
        /// Human-readable reason.
        reason: String,
    },

    /// No home directory could be determined for the store.
    #[error("cannot determine the data directory for the Doppel store")]
    NoDataDir,

    /// The official Claude app was not found.
    #[error("the Claude Desktop app was not found; install it from https://claude.ai/download")]
    BaseAppNotFound,

    /// The code-signing identity the settings ask for does not exist on this machine.
    #[error("the code-signing identity {0:?} was not found in the keychain")]
    SigningIdentityMissing(String),

    /// The identity exists, but macOS does not trust it for code signing (the trust step of the setup was
    /// skipped, cancelled or undone).
    #[error(
        "the code-signing identity {0:?} is not trusted for code signing; run `doppel signing setup` (or press \"Set up signing\" in Settings) to fix it"
    )]
    SigningIdentityUntrusted(String),

    /// The instance is running, so it cannot be rebuilt or deleted.
    #[error("{0:?} is running; quit it first")]
    InstanceRunning(String),

    /// A platform backend failed.
    #[error("{0}")]
    Platform(String),

    /// The operation is not available on this operating system or build strategy.
    #[error("not supported on this platform: {0}")]
    Unsupported(String),
}

impl Error {
    /// Wraps an I/O error with the path it happened on.
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }

    /// Builds the "not found" error for an instance id.
    #[must_use]
    pub fn instance_not_found(id: Uuid) -> Self {
        Self::NotFound(id.to_string())
    }
}
