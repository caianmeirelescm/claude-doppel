//! The error type of the operations layer and the process exit codes.

use thiserror::Error;

/// What the CLI prints when the official Claude app is not installed.
pub const BASE_MISSING_MESSAGE: &str = "Claude Desktop is not installed. Download it from https://claude.ai/download and run this command again.";

/// Generic failure.
pub const EXIT_FAILURE: u8 = 1;
/// Invalid command line (the code `clap` uses).
pub const EXIT_USAGE: u8 = 2;
/// The official Claude app is not installed (`create`, `rebuild`, `adopt`).
pub const EXIT_BASE_MISSING: u8 = 3;

/// Convenience alias for the operations layer.
pub type Result<T, E = CliError> = std::result::Result<T, E>;

/// Why an operation failed.
#[derive(Debug, Error)]
pub enum CliError {
    /// The official Claude app was not found.
    #[error("{BASE_MISSING_MESSAGE}")]
    BaseMissing,

    /// An error of the core crate or of a platform backend.
    #[error(transparent)]
    Core(doppel_core::Error),

    /// The input is not acceptable (a bad value, a missing file, a conflicting combination).
    #[error("{0}")]
    Invalid(String),

    /// The app cannot be adopted.
    #[error("{0}")]
    Adopt(String),

    /// The user answered no to a confirmation.
    #[error("cancelled")]
    Cancelled,

    /// `doctor` found problems.
    #[error("{failed} check(s) failed")]
    DoctorFailed {
        /// Number of failed checks.
        failed: usize,
    },

    /// A batch operation (`rebuild --all`) failed for some instances.
    #[error("{failed} of {total} instance(s) failed")]
    BatchFailed {
        /// Number of instances that failed.
        failed: usize,
        /// Number of instances attempted.
        total: usize,
    },
}

impl From<doppel_core::Error> for CliError {
    fn from(error: doppel_core::Error) -> Self {
        match error {
            doppel_core::Error::BaseAppNotFound => Self::BaseMissing,
            other => Self::Core(other),
        }
    }
}

impl CliError {
    /// The process exit code for this error.
    #[must_use]
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::BaseMissing => EXIT_BASE_MISSING,
            _ => EXIT_FAILURE,
        }
    }

    /// Shorthand for [`CliError::Invalid`].
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::Invalid(message.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_base_app_has_its_own_exit_code_and_message() {
        let error = CliError::from(doppel_core::Error::BaseAppNotFound);
        assert_eq!(error.exit_code(), EXIT_BASE_MISSING);
        assert_eq!(error.to_string(), BASE_MISSING_MESSAGE);
        assert!(error.to_string().contains("https://claude.ai/download"));
    }

    #[test]
    fn other_errors_exit_with_one() {
        let error = CliError::from(doppel_core::Error::NotFound("x".into()));
        assert_eq!(error.exit_code(), EXIT_FAILURE);
        assert_eq!(CliError::Cancelled.exit_code(), EXIT_FAILURE);
    }
}
