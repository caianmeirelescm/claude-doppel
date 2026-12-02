//! The `doppel` command line as a library.
//!
//! * [`ops`]: every operation (`list`, `create`, `edit`, `rebuild`, `delete`, `adopt`, `login`, `doctor`,
//!   `settings`) as a plain function that takes a [`Context`] and returns structured results. The Tauri app
//!   calls these same functions, passing its own progress callback.
//! * [`context`]: the [`Context`] (store, backend, folders) and the global [`Options`].
//! * [`args`], [`run`], [`render`]: the `clap` definition, the dispatcher and the text output of the binary.
//! * [`inspect`], [`icon`], [`backend`], [`notify`]: the pieces the operations are built from.
//!
//! Exit codes: `0` success, `1` failure (or a `doctor` run with failed checks), `2` usage error, `3` the
//! official Claude app is not installed (`create`, `rebuild`, `adopt`).

pub mod args;
pub mod backend;
pub mod context;
pub mod error;
pub mod icon;
pub mod inspect;
pub mod notify;
pub mod ops;
pub mod render;
pub mod run;

pub use context::{Context, Options, PlatformFactory, choose_apps_dir, default_apps_dir};
pub use error::{
    BASE_MISSING_MESSAGE, CliError, EXIT_BASE_MISSING, EXIT_FAILURE, EXIT_USAGE, Result,
};
