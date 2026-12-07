//! The events the backend emits, and the sink they go through (so the logic can be tested without a window).
//!
//! | event              | payload                                                        |
//! |--------------------|----------------------------------------------------------------|
//! | `build-progress`   | [`BuildProgress`]: `{ instanceKey, step, index, total, label }` |
//! | `build-finished`   | [`BuildFinished`]: `{ instanceKey, operation, result }`         |
//! | `build-failed`     | [`BuildFailed`]: `{ instanceKey, operation, error }`            |
//! | `base-app-changed` | [`AppStatus`](crate::types::AppStatus)                          |
//! | `update-progress`  | [`UpdateProgress`]: `{ phase }`                                 |
//! | `menu-check-for-updates` | none: "Check for Updates…" was chosen in the app menu (macOS) |

use doppel_core::BuildStep;
use serde::Serialize;

use crate::error::ApiError;
use crate::types::{AppStatus, BuildResult};
use crate::updater::UpdatePhase;

/// Name of the progress event.
pub const BUILD_PROGRESS: &str = "build-progress";
/// Name of the success event.
pub const BUILD_FINISHED: &str = "build-finished";
/// Name of the failure event.
pub const BUILD_FAILED: &str = "build-failed";
/// Name of the event that reports Claude Desktop appearing or disappearing.
pub const BASE_APP_CHANGED: &str = "base-app-changed";
/// Name of the event that reports where an update of Doppel itself is.
pub const UPDATE_PROGRESS: &str = "update-progress";
/// Name of the event that asks the page to check for a newer Doppel (the "Check for Updates…" menu item).
pub const MENU_CHECK_FOR_UPDATES: &str = "menu-check-for-updates";

/// An update of Doppel itself reached a phase.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateProgress {
    /// `downloading`, `verifying`, `installing` or `restarting`.
    pub phase: UpdatePhase,
}

/// Which command a build event belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    /// `create_instance`.
    Create,
    /// `edit_instance`.
    Edit,
    /// `rebuild_instance`.
    Rebuild,
    /// One instance of `rebuild_outdated`.
    RebuildOutdated,
    /// `adopt_instance`.
    Adopt,
    /// `restore_kept_profile`.
    Restore,
}

/// A build step started. The bar position is `index / (total - 1)`; the last step is `done`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildProgress {
    /// The key the command was called with (the requested name for `create_instance`, the instance id for
    /// each instance of `rebuild_outdated`).
    pub instance_key: String,
    /// The step, in `snake_case` (`validate`, `copy`, `wrap`, `plist`, `icon`, `sign`, `verify`, `swap`,
    /// `register`, `done`).
    pub step: BuildStep,
    /// Zero-based position of the step.
    pub index: usize,
    /// Number of steps.
    pub total: usize,
    /// English text for the step ("Copying the app").
    pub label: String,
}

impl BuildProgress {
    /// The payload for `step`.
    #[must_use]
    pub fn new(instance_key: &str, step: BuildStep) -> Self {
        Self {
            instance_key: instance_key.to_owned(),
            step,
            index: step.index(),
            total: BuildStep::ALL.len(),
            label: step.label().to_owned(),
        }
    }
}

/// A build finished.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildFinished {
    /// Same key as the progress events.
    pub instance_key: String,
    /// Which command.
    pub operation: Operation,
    /// The instance and the warnings.
    pub result: BuildResult,
}

/// A build failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildFailed {
    /// Same key as the progress events.
    pub instance_key: String,
    /// Which command.
    pub operation: Operation,
    /// Why.
    pub error: ApiError,
}

/// Anything the backend tells the frontend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// See [`BuildProgress`].
    Progress(BuildProgress),
    /// See [`BuildFinished`].
    Finished(BuildFinished),
    /// See [`BuildFailed`].
    Failed(BuildFailed),
    /// See [`AppStatus`].
    BaseAppChanged(AppStatus),
    /// See [`UpdateProgress`].
    UpdateProgress(UpdateProgress),
}

impl Event {
    /// The event name the frontend listens to.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Progress(_) => BUILD_PROGRESS,
            Self::Finished(_) => BUILD_FINISHED,
            Self::Failed(_) => BUILD_FAILED,
            Self::BaseAppChanged(_) => BASE_APP_CHANGED,
            Self::UpdateProgress(_) => UPDATE_PROGRESS,
        }
    }

    /// The payload as JSON.
    #[must_use]
    pub fn payload(&self) -> serde_json::Value {
        let value = match self {
            Self::Progress(p) => serde_json::to_value(p),
            Self::Finished(p) => serde_json::to_value(p),
            Self::Failed(p) => serde_json::to_value(p),
            Self::BaseAppChanged(p) => serde_json::to_value(p),
            Self::UpdateProgress(p) => serde_json::to_value(p),
        };
        value.unwrap_or(serde_json::Value::Null)
    }
}

/// Where events go: the Tauri app handle in the app, a list in tests.
pub trait EventSink: Send + Sync {
    /// Delivers one event. Must not block and must not fail the operation.
    fn emit(&self, event: Event);
}
