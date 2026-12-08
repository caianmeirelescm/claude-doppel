//! The environment an operation runs in: the store, the backend, and where apps and data go.
//!
//! The command line builds a [`Context`] with [`Context::open`] from its global flags; the GUI (or a test)
//! can build one with [`Context::new`] and any [`Platform`].

use std::path::{Path, PathBuf};
use std::sync::Arc;

use doppel_core::{BaseApp, DataLayout, Instance, LoginLink, Platform, QuitMode, Settings, Store};

use crate::backend;
use crate::error::{CliError, Result};
use crate::notify;

/// How the backend is created for a destination folder (instances normally go to the apps folder; an adopted
/// app is rebuilt next to where it already lives).
pub type PlatformFactory = Arc<dyn Fn(&Path) -> Result<Box<dyn Platform>> + Send + Sync>;

/// Environment variable that makes the instance launcher skip its update prompt for one launch.
pub const SKIP_UPDATE_CHECK_ENV: &str = "DOPPEL_SKIP_UPDATE_CHECK";

/// The system-wide apps folder, the first choice for new instance apps.
pub const SYSTEM_APPS_DIR: &str = "/Applications";

/// Picks the default folder for new instance apps: `system` when the current user can write to it, otherwise
/// `user` (the per-user apps folder, created when missing) so a Mac where `/Applications` is not writable (a
/// standard account) still works. Falls back to `system` when there is no `user` folder to offer, or it cannot
/// be created, so the error the user sees names the usual folder.
///
/// Both folders are parameters so tests can use temporary ones; [`default_apps_dir`] passes the real ones.
#[must_use]
pub fn choose_apps_dir(system: &Path, user: Option<&Path>) -> PathBuf {
    if is_writable_dir(system) {
        return system.to_path_buf();
    }
    match user {
        Some(user) if is_writable_dir(user) || std::fs::create_dir_all(user).is_ok() => {
            user.to_path_buf()
        }
        _ => system.to_path_buf(),
    }
}

/// The default folder for new instance apps on this machine: `/Applications` if writable, else `~/Applications`
/// (same rule as `install.sh`). On Windows it is a folder of the Start menu. Anything the user configured (`--apps-dir`, `DOPPEL_APPS_DIR`) wins over this.
#[must_use]
pub fn default_apps_dir() -> PathBuf {
    #[cfg(windows)]
    if let Some(dir) = doppel_platform::windows::default_dest_dir() {
        return dir;
    }
    let user = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
        .map(|home| home.join("Applications"));
    choose_apps_dir(Path::new(SYSTEM_APPS_DIR), user.as_deref())
}

/// Whether `dir` is a directory the current user can create entries in (checked with `access(2)`, so group
/// membership and ACL-free permissions are honored; nothing is written).
fn is_writable_dir(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let Ok(c_path) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else {
            return false;
        };
        // SAFETY: `c_path` is a valid NUL-terminated string that outlives the call.
        unsafe { libc::access(c_path.as_ptr(), libc::W_OK) == 0 }
    }
    #[cfg(not(unix))]
    {
        std::fs::metadata(dir).is_ok_and(|m| !m.permissions().readonly())
    }
}

/// The global settings of a run: the global flags and environment variables of the command line.
#[derive(Debug, Clone)]
pub struct Options {
    /// Folder that holds the store; `None` uses `DOPPEL_HOME` or the default location.
    pub home: Option<PathBuf>,
    /// Folder that receives the instance apps. Default: [`default_apps_dir`] (`/Applications`, or
    /// `~/Applications` when `/Applications` is not writable).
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
    /// Post desktop notifications (default). `false` keeps a run silent: tests of a crate that uses this one as a
    /// dependency (`cfg!(test)` does not reach across crates) turn it off.
    pub notifications: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            home: None,
            apps_dir: default_apps_dir(),
            data_root: None,
            launcher: None,
            register: true,
            amfi_smoke: true,
            dry_run: false,
            trash_dir: None,
            notifications: true,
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
    /// Whether [`Context::notify`] may post a real desktop notification (see [`Context::quiet`]).
    pub notifications: bool,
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
            .field("notifications", &self.notifications)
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
            notifications: true,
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
        context.notifications = options.notifications;
        Ok(context)
    }

    /// This context with desktop notifications switched off: [`Context::notify`] then does nothing. For tests that
    /// build a context of their own in a crate that depends on this one.
    #[must_use]
    pub fn quiet(mut self) -> Self {
        self.notifications = false;
        self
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

    /// Where the app of an instance with this name is built, in [`Context::apps_dir`].
    #[must_use]
    pub fn app_path_for(&self, name: &str) -> PathBuf {
        self.platform.app_path_for(&self.apps_dir, name)
    }

    /// Where the data directories of new instances go.
    #[must_use]
    pub fn data_layout(&self) -> DataLayout {
        self.platform.data_layout(&self.data_root)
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
    /// A `base_app_path` setting that points at nothing counts as "not installed" too, where instances are copies
    /// of that app.
    pub fn require_base(&self) -> Result<BaseApp> {
        let settings = self.settings()?;
        if let Some(path) = &settings.base_app_path {
            if self.platform.strategy().needs_rebuild_on_update() && !path.exists() {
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

    /// Opens the official Claude app on its own profile (or only prints that it would, in dry-run mode).
    pub fn launch_official(&self, base: &BaseApp) -> Result<()> {
        if self.dry_run {
            println!("dry-run: open {}", base.path.display());
            return Ok(());
        }
        Ok(self.platform.launch_official(base)?)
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

    /// Hands a sign-in link to an instance (or only prints that it would, without the link, in dry-run mode).
    pub fn open_link(&self, instance: &Instance, link: &LoginLink) -> Result<()> {
        if self.dry_run {
            println!("dry-run: sign in {}", instance.app_path.display());
            return Ok(());
        }
        Ok(self.platform.open_link(instance, link)?)
    }

    /// Asks an instance to quit (or only prints that it would, in dry-run mode).
    pub fn quit(&self, instance: &Instance) -> Result<()> {
        if self.dry_run {
            println!("dry-run: quit {}", instance.app_path.display());
            return Ok(());
        }
        Ok(self.platform.quit(instance, QuitMode::Ask)?)
    }

    /// Asks the official Claude app to quit (or only prints that it would, in dry-run mode).
    pub fn quit_official(&self, base: &BaseApp) -> Result<()> {
        if self.dry_run {
            println!("dry-run: quit {}", base.path.display());
            return Ok(());
        }
        Ok(self.platform.quit_official(base)?)
    }

    /// Asks the official app at `base` to quit, and only that one (or only prints that it would, in dry-run mode).
    pub fn quit_base(&self, base: &BaseApp) -> Result<()> {
        if self.dry_run {
            println!("dry-run: quit {}", base.path.display());
            return Ok(());
        }
        Ok(self.platform.quit_base(base)?)
    }

    /// Posts a desktop notification (or only prints it, in dry-run mode). Failures are ignored: a
    /// notification is a courtesy.
    pub fn notify(&self, title: &str, message: &str) {
        if self.dry_run {
            println!("dry-run: notify {title}: {message}");
        } else if self.notifications {
            notify::post(title, message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_writable_system_folder_wins() {
        let dir = tempfile::tempdir().unwrap();
        let system = dir.path().join("system");
        let user = dir.path().join("home/Applications");
        std::fs::create_dir_all(&system).unwrap();
        assert_eq!(choose_apps_dir(&system, Some(&user)), system);
        assert!(
            !user.exists(),
            "the per-user folder is not created when it is not needed"
        );
    }

    #[test]
    fn a_missing_system_folder_falls_back_to_the_user_folder_and_creates_it() {
        let dir = tempfile::tempdir().unwrap();
        let system = dir.path().join("no-such-system-folder");
        let user = dir.path().join("home/Applications");
        assert_eq!(choose_apps_dir(&system, Some(&user)), user);
        assert!(user.is_dir());
        // A second call finds the folder it created.
        assert_eq!(choose_apps_dir(&system, Some(&user)), user);
    }

    #[cfg(unix)]
    #[test]
    fn a_read_only_system_folder_falls_back_to_the_user_folder() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let system = dir.path().join("system");
        let user = dir.path().join("home/Applications");
        std::fs::create_dir_all(&system).unwrap();
        std::fs::set_permissions(&system, std::fs::Permissions::from_mode(0o555)).unwrap();
        // The superuser can write anywhere, so there is nothing to fall back from.
        let expected = if is_writable_dir(&system) {
            &system
        } else {
            &user
        };
        let chosen = choose_apps_dir(&system, Some(&user));
        // Restore the permissions so the temporary folder can be removed.
        std::fs::set_permissions(&system, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(&chosen, expected);
    }

    #[test]
    fn an_existing_user_folder_is_used_as_is() {
        let dir = tempfile::tempdir().unwrap();
        let system = dir.path().join("none");
        let user = dir.path().join("Applications");
        std::fs::create_dir_all(&user).unwrap();
        std::fs::write(user.join("keep.txt"), "x").unwrap();
        assert_eq!(choose_apps_dir(&system, Some(&user)), user);
        assert!(user.join("keep.txt").is_file());
    }

    #[test]
    fn with_no_usable_folder_the_system_folder_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let system = dir.path().join("none");
        assert_eq!(choose_apps_dir(&system, None), system);
        // A user "folder" that cannot be created (its parent is a file).
        let file = dir.path().join("file");
        std::fs::write(&file, "x").unwrap();
        assert_eq!(
            choose_apps_dir(&system, Some(&file.join("Applications"))),
            system
        );
    }

    #[test]
    fn a_file_is_not_a_writable_folder() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("f");
        std::fs::write(&file, "x").unwrap();
        assert!(!is_writable_dir(&file));
        assert!(is_writable_dir(dir.path()));
    }

    #[test]
    fn options_are_noisy_by_default_and_can_be_quiet() {
        assert!(Options::default().notifications);
    }
}
