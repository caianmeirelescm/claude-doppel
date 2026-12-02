//! The error every command returns: `{ code, message }`.
//!
//! The `code` is stable and meant for the frontend to branch on; the `message` is for people.

use doppel_cli::CliError;
use doppel_core::Error as CoreError;
use serde::Serialize;

/// Machine-readable reason of an [`ApiError`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The official Claude Desktop app is not installed (the CLI's exit code 3).
    ClaudeMissing,
    /// Another build is already running.
    Busy,
    /// The input is not acceptable (bad name, bad icon, duplicate, limit reached, ...).
    Invalid,
    /// No instance matches the key.
    NotFound,
    /// The instance is running and the operation needs it closed.
    Running,
    /// The code-signing identity the settings ask for does not exist.
    SigningMissing,
    /// The "Doppel Local Signing" certificate exists but is not trusted for code signing: run the setup again.
    SigningUntrusted,
    /// The operating system has no backend yet.
    Unsupported,
    /// The apps to quit for a login changed since the plan was shown.
    PlanChanged,
    /// The operation was cancelled.
    Cancelled,
    /// Anything else.
    Failed,
}

/// The error of a command, serialized as `{ "code": "...", "message": "..." }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApiError {
    /// What went wrong, for programs.
    pub code: ErrorCode,
    /// What went wrong, for people (English).
    pub message: String,
}

/// Result alias of the command layer.
pub type ApiResult<T> = Result<T, ApiError>;

impl ApiError {
    /// An error with the given code.
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// Shorthand for [`ErrorCode::Invalid`].
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Invalid, message)
    }

    /// Shorthand for [`ErrorCode::Failed`].
    pub fn failed(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Failed, message)
    }

    /// Another build is in progress.
    #[must_use]
    pub fn busy() -> Self {
        Self::new(
            ErrorCode::Busy,
            "Another build is already running. Wait for it to finish and try again.",
        )
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ApiError {}

impl From<CliError> for ApiError {
    fn from(error: CliError) -> Self {
        let message = error.to_string();
        let code = match error {
            CliError::BaseMissing => ErrorCode::ClaudeMissing,
            CliError::Invalid(_) | CliError::Adopt(_) => ErrorCode::Invalid,
            CliError::Cancelled => ErrorCode::Cancelled,
            CliError::DoctorFailed { .. } | CliError::BatchFailed { .. } => ErrorCode::Failed,
            CliError::Core(core) => return Self::from(core),
        };
        Self::new(code, message)
    }
}

impl From<CoreError> for ApiError {
    fn from(error: CoreError) -> Self {
        let message = error.to_string();
        let code = match error {
            CoreError::BaseAppNotFound => ErrorCode::ClaudeMissing,
            CoreError::NotFound(_) => ErrorCode::NotFound,
            CoreError::InstanceRunning(_) => ErrorCode::Running,
            CoreError::SigningIdentityMissing(_) => ErrorCode::SigningMissing,
            CoreError::SigningIdentityUntrusted(_) => ErrorCode::SigningUntrusted,
            CoreError::Unsupported(_) => ErrorCode::Unsupported,
            CoreError::InvalidName(_)
            | CoreError::InvalidSlug(_)
            | CoreError::DuplicateName(_)
            | CoreError::DuplicateSlug(_)
            | CoreError::DuplicateBundleId(_)
            | CoreError::DuplicateDataDir(_)
            | CoreError::OverlappingDataDir { .. }
            | CoreError::KeptConflict { .. }
            | CoreError::AmbiguousKept { .. }
            | CoreError::MaxInstancesReached { .. }
            | CoreError::InvalidSetting { .. }
            | CoreError::InvalidVersion { .. }
            | CoreError::ImmutableField(_) => ErrorCode::Invalid,
            _ => ErrorCode::Failed,
        };
        Self::new(code, message)
    }
}

impl From<doppel_icons::IconError> for ApiError {
    fn from(error: doppel_icons::IconError) -> Self {
        Self::invalid(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_as_code_and_message() {
        let json = serde_json::to_value(ApiError::busy()).unwrap();
        assert_eq!(json["code"], "busy");
        assert!(json["message"].as_str().unwrap().contains("build"));
        assert_eq!(json.as_object().unwrap().len(), 2);
    }

    #[test]
    fn a_missing_claude_app_is_claude_missing_with_the_cli_message() {
        let error = ApiError::from(CliError::BaseMissing);
        assert_eq!(error.code, ErrorCode::ClaudeMissing);
        assert_eq!(error.message, doppel_cli::BASE_MISSING_MESSAGE);
        // The same case reached through the core error (exit code 3 in the CLI).
        let from_core = ApiError::from(CliError::from(CoreError::BaseAppNotFound));
        assert_eq!(from_core.code, ErrorCode::ClaudeMissing);
        assert_eq!(
            serde_json::to_value(&from_core).unwrap()["code"],
            "claude_missing"
        );
    }

    #[test]
    fn other_errors_map_to_their_codes() {
        let cases = [
            (CliError::invalid("x"), ErrorCode::Invalid),
            (CliError::Cancelled, ErrorCode::Cancelled),
            (
                CliError::from(CoreError::NotFound("w".into())),
                ErrorCode::NotFound,
            ),
            (
                CliError::from(CoreError::InstanceRunning("w".into())),
                ErrorCode::Running,
            ),
            (
                CliError::from(CoreError::MaxInstancesReached { max: 2 }),
                ErrorCode::Invalid,
            ),
            (
                CliError::from(CoreError::SigningIdentityMissing("x".into())),
                ErrorCode::SigningMissing,
            ),
            (
                CliError::from(CoreError::SigningIdentityUntrusted("x".into())),
                ErrorCode::SigningUntrusted,
            ),
            (
                CliError::from(CoreError::Unsupported("x".into())),
                ErrorCode::Unsupported,
            ),
            (
                CliError::from(CoreError::Platform("x".into())),
                ErrorCode::Failed,
            ),
            (
                CliError::BatchFailed {
                    failed: 1,
                    total: 2,
                },
                ErrorCode::Failed,
            ),
        ];
        for (error, code) in cases {
            let text = error.to_string();
            let mapped = ApiError::from(error);
            assert_eq!(mapped.code, code, "{text}");
            assert_eq!(mapped.message, text);
        }
    }
}
