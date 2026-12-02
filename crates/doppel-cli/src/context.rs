//! The environment an operation runs in: the store, the backend, and where apps and data go.
//!
//! The command line builds a [`Context`] with [`Context::open`] from its global flags; the GUI (or a test)
//! can build one with [`Context::new`] and any [`Platform`].

use std::path::{Path, PathBuf};
use std::sync::Arc;

use doppel_core::{BaseApp, Instance, Platform, Settings, Store};

use crate::backend;
use crate::error::{CliError, Result};
use crate::notify;

/// How the backend is created for a destination folder (instances normally go to the apps folder; an adopted
/// app is rebuilt next to where it already lives).
pub type PlatformFactory = Arc<dyn Fn(&Path) -> Result<Box<dyn Platform>> + Send + Sync>;

/// Environment variable that makes the instance launcher skip its update prompt for one launch.
pub const SKIP_UPDATE_CHECK_ENV: &str = "DOPPEL_SKIP_UPDATE_CHECK";

/// The global settings of a run: the global flags and environment variables of the command line.
#[derive(Debug, Clone)]
pub struct Options {
    /// Folder that holds the store; `None` uses `DOPPEL_HOME` or the default location.
    pub home: Option<PathBuf>,
    /// Folder that receives the instance apps. Default `/Applications`.
    pub apps_dir: PathBuf,
    /// Folder that holds the data directories of instances; `None` uses the platform default
    /// (`~/Library/Application Support`).
    pub data_root: Option<PathBuf>,
    /// The launcher binary to install into instances; `None` looks for it next to the `doppel` executable.
    pub launcher: Option<PathBuf>,
    /// Register new apps with Launch Services and refresh the Dock.
    pub register: bool,
    /// Run the AMFI smoke check during builds.
    pub amfi_smoke: bool,
    /// Print opening, quitting and notifications instead of doing them (tests).
    pub dry_run: bool,
    /// Move trashed apps into this folder instead of the Trash (tests).
    pub trash_dir: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            home: None,
            apps_dir: PathBuf::from("/Applications"),
            data_root: None,
            launcher: None,
            register: true,
            amfi_smoke: true,
            dry_run: false,
            trash_dir: None,
        }
    }
}

/// Everything an operation needs.
pub struct Context {
    /// The instance store.
    pub store: Store,
    /// Folder that receives the instance apps.
    pub apps_dir: PathBuf,
    /// Folder that holds instance data directories (and, on macOS, the browsers' data).
    pub data_root: PathBuf,
    /// Print opening, quitting and notifications instead of doing them.
    pub dry_run: bool,
    platform: Box<dyn Platform>,
    factory: PlatformFactory,
}

impl std::fmt::Debug for Context {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Context")
            .field("store", &self.store)
            .field("apps_dir", &self.apps_dir)
            .field("data_root", &self.data_root)
            .field("dry_run", &self.dry_run)
            .finish_non_exhaustive()
    }
}

impl Context {
    /// A context with an explicit store and backend factory. The factory is called with the apps folder for the
    /// main backend, and with other folders when an operation builds elsewhere (`adopt`).
    pub fn new(
        store: Store,
        apps_dir: PathBuf,
        data_root: PathBuf,
        factory: PlatformFactory,
    ) -> Result<Self> {
        let platform = factory(&apps_dir)?;
        Ok(Self {
            store,
            apps_dir,
            data_root,
            dry_run: false,
            platform,
            factory,
        })
    }

    /// Opens the store and the backend for this operating system from the global options.
    pub fn open(options: Options) -> Result<Self> {
        let store = match &options.home {
            Some(home) => Store::in_dir(home),
            None => Store::open()?,
        };
        let settings = store.settings()?;
        let data_root = match &options.data_root {
            Some(root) => root.clone(),
            None => doppel_core::default_data_root()?,
        };
        let apps_dir = options.apps_dir.clone();
        let factory: PlatformFactory = {
            let options = options.clone();
            let data_root = data_root.clone();
            Arc::new(move |dest: &Path| {
                backend::make_platform(&options, &settings, dest, &data_root)
            })
        };
        let mut context = Self::new(store, apps_dir, data_root, factory)?;
        context.dry_run = options.dry_run;
        Ok(context)
    }

    /// The backend that builds into [`Context::apps_dir`].
    #[must_use]
    pub fn platform(&self) -> &dyn Platform {
        self.platform.as_ref()
    }

    /// A backend that builds into another folder.
    pub fn platform_for(&self, dest_dir: &Path) -> Result<Box<dyn Platform>> {
        (self.factory)(dest_dir)
    }

    /// The backend to build an existing instance with: it builds into the folder the app already lives in, so a
    /// rebuild (or a rename) of an instance adopted in `~/Applications` does not leave a second copy in the
    /// default apps folder. Falls back to the main backend when the app path has no parent folder.
    pub fn platform_for_instance(&self, instance: &Instance) -> Result<Box<dyn Platform>> {
        match instance
            .app_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
        {
            Some(dir) => self.platform_for(dir),
            None => self.platform_for(&self.apps_dir),
        }
    }

    /// Where the app of an instance with this name is built: `<apps_dir>/<name>.app`.
    #[must_use]
    pub fn app_path_for(&self, name: &str) -> PathBuf {
        self.apps_dir.join(format!("{name}.app"))
    }

    /// The folder that holds the store file (and the copies of custom icons).
    #[must_use]
    pub fn home_dir(&self) -> PathBuf {
        self.store
            .path()
            .parent()
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
    }

    /// The current settings.
    pub fn settings(&self) -> Result<Settings> {
        Ok(self.store.settings()?)
    }

    /// Finds the official Claude app, or fails with [`CliError::BaseMissing`].
    ///
    /// A `base_app_path` setting that points at nothing counts as "not installed" too.
    pub fn require_base(&self) -> Result<BaseApp> {
        let settings = self.settings()?;
        if let Some(path) = &settings.base_app_path {
            if !path.exists() {
                return Err(CliError::BaseMissing);
            }
        }
        Ok(self.platform.discover_base()?)
    }

    /// Opens an instance (or only prints that it would, in dry-run mode).
    pub fn launch(&self, instance: &Instance) -> Result<()> {
        if self.dry_run {
            println!("dry-run: launch {}", instance.app_path.display());
            return Ok(());
        }
        Ok(self.platform.launch(instance)?)
    }

    /// Opens an instance and asks its launcher to skip the update prompt for this one launch (or only prints
    /// that it would, in dry-run mode). For the recovery launch after an accepted update failed: without it the
    /// old launcher would offer the same update again.
    pub fn launch_skipping_update_check(&self, instance: &Instance) -> Result<()> {
        if self.dry_run {
            println!(
                "dry-run: launch {} env {SKIP_UPDATE_CHECK_ENV}=1",
                instance.app_path.display()
            );
            return Ok(());
        }
        Ok(self.platform.launch_skipping_update_check(instance)?)
    }

    /// Asks an instance to quit (or only prints that it would, in dry-run mode).
    pub fn quit(&self, instance: &Instance) -> Result<()> {
        if self.dry_run {
            println!("dry-run: quit {}", instance.app_path.display());
            return Ok(());
        }
        Ok(self.platform.quit(instance)?)
    }

    /// Posts a desktop notification (or only prints it, in dry-run mode). Failures are ignored: a
    /// notification is a courtesy.
    pub fn notify(&self, title: &str, message: &str) {
        if self.dry_run {
            println!("dry-run: notify {title}: {message}");
        } else {
            notify::post(title, message);
        }
    }
}
