//! Windows backend: an instance is a shortcut that starts the installed Claude (MSIX) on a data folder of its own.
//!
//! The shortcut runs a copy of the Doppel launcher with the instance id; the launcher starts Claude. Nothing of
//! Claude is copied, so there is nothing to rebuild when it updates. See `docs/spikes/m7-windows.md`.

mod context;
mod guard;
mod icon;
mod launch;
mod package;
mod process;
mod recycle;
mod resident;
mod shortcut;
mod window;

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use doppel_core::paths::{lowercase_parts, resolve, same_app};
use doppel_core::{
    BaseApp, BuildOptions, BuildOutcome, BuildStep, DataLayout, DataLocations, Error, Instance,
    InstanceHealth, InstanceLock, InstanceStrategy, LocalSigningStatus, LoginLink, LoginMode,
    Platform, ProgressFn, QuitMode, Result, SigningIdentity, Version,
};

pub use launch::Start;
pub use package::Package;
pub use recycle::{MoveToDir, RecycleBin, Recycler};
pub use shortcut::{INSTANCE_FLAG, LAUNCHER_EXE, app_user_model_id};

use guard::Roots;
use shortcut::Link;

/// Backend name.
pub const NAME: &str = "windows";
/// What the names of instance data folders start with (`Claude-Data\Doppel-<slug>`), apart from Anthropic's own.
pub const DATA_PREFIX: &str = "Doppel-";
/// With this variable every folder of the backend is below the given one, and nothing outside it is touched: no real
/// package, Recycle Bin, shell notification or foreign process. For tests of whole programs.
pub const TEST_ROOT_ENV: &str = "DOPPEL_TEST_ROOT";

/// The Start menu folder that receives the shortcuts, below `%APPDATA%`.
const DEST_DIR: &str = r"Microsoft\Windows\Start Menu\Programs\Claude Instances";

/// The Windows backend.
#[derive(Debug, Clone)]
pub struct WindowsPlatform {
    roots: Roots,
    dest_dir: PathBuf,
    data: DataLayout,
    /// The launcher to install.
    launcher: Option<PathBuf>,
    lock_dir: PathBuf,
    preferred_family: Option<String>,
    recycler: Arc<dyn Recycler>,
    test_root: Option<PathBuf>,
}

fn test_root() -> Option<PathBuf> {
    std::env::var_os(TEST_ROOT_ENV)
        .filter(|root| !root.is_empty())
        .map(PathBuf::from)
}

/// The Start menu folder that receives the shortcuts.
#[must_use]
pub fn default_dest_dir() -> Option<PathBuf> {
    let roaming = match test_root() {
        Some(root) => root.join("Roaming"),
        None => PathBuf::from(std::env::var_os("APPDATA")?),
    };
    Some(roaming.join(DEST_DIR))
}

impl WindowsPlatform {
    /// The backend of this user.
    ///
    /// # Errors
    /// On an unsupported Windows, and inside Claude's own package, where Windows would redirect every file written.
    pub fn new() -> Result<Self> {
        if let Some(root) = test_root() {
            return Ok(Self::for_tests(&root));
        }
        context::ensure_supported_windows()?;
        let folder = |name: &str| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .ok_or(Error::NoDataDir)
        };
        let roots = Roots {
            home: folder("USERPROFILE")?,
            local: folder("LOCALAPPDATA")?,
            roaming: folder("APPDATA")?,
        };
        context::ensure_real_app_data(&roots.local, &roots.roaming)?;
        Ok(Self::in_roots(roots, Arc::new(RecycleBin), None))
    }

    /// A backend that lives entirely below `root`.
    #[must_use]
    pub fn for_tests(root: &Path) -> Self {
        let roots = Roots {
            home: root.to_path_buf(),
            local: root.join("Local"),
            roaming: root.join("Roaming"),
        };
        let recycler = Arc::new(MoveToDir(root.join("recycled")));
        Self::in_roots(roots, recycler, Some(root.to_path_buf()))
    }

    fn in_roots(roots: Roots, recycler: Arc<dyn Recycler>, test_root: Option<PathBuf>) -> Self {
        Self {
            dest_dir: roots.roaming.join(DEST_DIR),
            data: DataLayout::new(roots.local.join("Claude-Data")).with_prefix(DATA_PREFIX),
            launcher: None,
            lock_dir: roots
                .roaming
                .join("Doppel")
                .join(crate::lock::LOCK_DIR_NAME),
            preferred_family: None,
            recycler,
            test_root,
            roots,
        }
    }

    /// The folder that receives the shortcuts.
    #[must_use]
    pub fn dest_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.dest_dir = dir.into();
        self
    }

    /// The folder that receives the data folders of new instances.
    #[must_use]
    pub fn data_root(mut self, dir: impl Into<PathBuf>) -> Self {
        self.data = DataLayout::new(dir).with_prefix(DATA_PREFIX);
        self
    }

    /// The launcher to install.
    #[must_use]
    pub fn launcher_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.launcher = Some(path.into());
        self
    }

    /// The folder of the build locks.
    #[must_use]
    pub fn lock_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.lock_dir = dir.into();
        self
    }

    /// The package family to prefer when more than one is installed.
    #[must_use]
    pub fn preferred_family(mut self, family: Option<String>) -> Self {
        self.preferred_family = family;
        self
    }

    /// What takes deleted data folders.
    #[must_use]
    pub fn recycler(mut self, recycler: Arc<dyn Recycler>) -> Self {
        self.recycler = recycler;
        self
    }

    fn support_dir(&self) -> PathBuf {
        self.roots.local.join("Doppel")
    }

    fn icons_dir(&self) -> PathBuf {
        self.support_dir().join("icons")
    }

    /// Where the installed launcher is: one copy, shared by every instance.
    #[must_use]
    pub fn installed_launcher(&self) -> PathBuf {
        self.support_dir().join("bin").join(LAUNCHER_EXE)
    }

    /// The installed Claude package.
    ///
    /// # Errors
    /// [`Error::BaseAppNotFound`] when there is none.
    pub fn package(&self) -> Result<Package> {
        let packages = match &self.test_root {
            Some(root) => fs::read_dir(root.join("WindowsApps"))
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|entry| package::from_folder(&entry.path()))
                .collect(),
            None => package::installed(),
        };
        package::choose(packages, self.preferred_family.as_deref())
    }

    /// Starts Claude on the data folder of `instance`, with the caller's extra arguments. Used by the launcher.
    ///
    /// # Errors
    /// When Claude is not installed or cannot be started, or the data folder is not one an instance may use.
    pub fn start_claude(&self, instance: &Instance, extra: &[OsString]) -> Result<()> {
        self.check_data_dir(&instance.data_dir)?;
        let package = self.package()?;
        let config_dir = instance.claude_config_dir.as_deref();
        let start = Start::new(&instance.data_dir, extra, config_dir);
        if self.test_root.is_some() {
            let exe = package.exe();
            return launch::run(&exe, &start).map_err(|e| Error::io(&exe, e));
        }
        launch::claude(&self.roots.local, &package, &start)
    }

    /// Stays with a started instance until it ends, giving its windows their own taskbar button; returns at once when
    /// another process does that already. Used by the launcher.
    pub fn attend(&self, instance: &Instance) {
        let icon = Self::own_link(&instance.app_path, instance).map(|link| link.icon);
        let icon = icon.ok().filter(|icon| icon.is_file());
        let brand = window::Brand::of(instance, &self.installed_launcher(), icon.as_deref());
        resident::attend(self, instance, &brand);
    }

    /// The main processes of `instance`.
    #[must_use]
    pub fn processes(&self, instance: &Instance) -> Vec<u32> {
        process::of_data_dir(self.test_root.as_deref(), &instance.data_dir)
    }

    /// The main processes of the official app on its own profile: of `family` only, or of either edition.
    fn official_processes(&self, family: Option<&str>) -> Vec<u32> {
        process::official_of(process::main_processes(self.test_root.as_deref()), family)
    }

    fn quit_official_processes(&self, family: Option<&str>) -> Result<()> {
        process::quit(
            &self.official_processes(family),
            QuitMode::Ask,
            "Claude",
            || self.official_processes(family),
        )
    }

    fn check_data_dir(&self, data_dir: &Path) -> Result<()> {
        if let Some(root) = &self.test_root {
            let inside =
                lowercase_parts(&resolve(data_dir)).starts_with(&lowercase_parts(&resolve(root)));
            if !inside {
                return Err(Error::Platform(format!(
                    "{} is outside the test folder",
                    data_dir.display()
                )));
            }
        }
        guard::check_data_dir(data_dir, &self.roots)
    }

    fn notify_shell(&self, path: &Path) {
        if self.test_root.is_none() {
            shortcut::notify_shell(path);
        }
    }

    /// The shortcut at `path`, if it is the one of `instance`.
    fn own_link(path: &Path, instance: &Instance) -> Result<Link> {
        let is_link = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(shortcut::EXTENSION));
        let meta = path.symlink_metadata().map_err(|e| Error::io(path, e))?;
        if !is_link || !meta.is_file() {
            return Err(Error::Platform(format!(
                "{} is not a shortcut",
                path.display()
            )));
        }
        let link = shortcut::read(path)?;
        if !link.belongs_to(instance) {
            return Err(Error::Platform(format!(
                "{} does not belong to this instance",
                path.display()
            )));
        }
        Ok(link)
    }

    /// Whether there is a shortcut of `instance` at `target` to replace; one of somebody else is an error.
    fn check_replaceable(target: &Path, instance: &Instance) -> Result<bool> {
        if target.symlink_metadata().is_err() {
            return Ok(false);
        }
        Self::own_link(target, instance).map(|_| true).map_err(|e| {
            Error::Platform(format!(
                "{e}; Doppel does not replace it. Move or delete that file and try again"
            ))
        })
    }

    /// Copies the launcher to its place, unless the same one is already there. The old file may be running: it is
    /// renamed out of the way first.
    fn install_launcher(&self) -> Result<PathBuf> {
        let target = self.installed_launcher();
        let Some(source) = self.launcher.as_ref().filter(|path| path.is_file()) else {
            return Err(Error::Platform(
                "the Doppel launcher was not found; reinstall Doppel for Claude".to_owned(),
            ));
        };
        let bytes = fs::read(source).map_err(|e| Error::io(source, e))?;
        if fs::read(&target).is_ok_and(|old| old == bytes) {
            return Ok(target);
        }
        let dir = target.parent().unwrap_or(&target);
        fs::create_dir_all(dir).map_err(|e| Error::io(dir, e))?;
        clean_old_launchers(dir);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let unique = format!("launcher-{}-{nanos}", std::process::id());
        let (fresh, old) = (
            dir.join(format!("{unique}.new")),
            dir.join(format!("{unique}.old")),
        );
        let placed = fs::write(&fresh, bytes)
            .and_then(|()| match fs::rename(&target, &old) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            })
            .and_then(|()| {
                fs::rename(&fresh, &target).inspect_err(|_| {
                    let _ = fs::rename(&old, &target);
                })
            });
        if let Err(e) = placed {
            let _ = fs::remove_file(&fresh);
            return Err(Error::io(&target, e));
        }
        let _ = fs::remove_file(&old);
        Ok(target)
    }

    fn remove_shortcut(&self, instance: &Instance) -> Result<Vec<String>> {
        let path = &instance.app_path;
        if path.symlink_metadata().is_err() {
            return Ok(Vec::new());
        }
        if let Err(why) = Self::own_link(path, instance) {
            return Ok(vec![format!("{why}; it was left alone")]);
        }
        fs::remove_file(path).map_err(|e| Error::io(path, e))?;
        self.notify_shell(path);
        Ok(Vec::new())
    }

    /// The folders inside the packages that hold what was written to `data_dir`, with the family of each. Both
    /// editions of Claude may have opened it.
    fn redirected(&self, data_dir: &Path) -> Vec<(&'static str, PathBuf)> {
        let roots = [
            (&self.roots.local, "Local"),
            (&self.roots.roaming, "Roaming"),
        ];
        let Some(inside) = roots
            .iter()
            .find_map(|(root, name)| Some(Path::new(name).join(relative_to(data_dir, root)?)))
        else {
            return Vec::new();
        };
        let packages = self.roots.local.join("Packages");
        package::FAMILIES
            .into_iter()
            .map(|family| {
                let cache = packages.join(family).join("LocalCache");
                (family, cache.join(&inside))
            })
            .filter(|(_, path)| path.is_dir())
            .collect()
    }

    /// The data folder, if it is a plain folder that can be recycled.
    fn check_recyclable(&self, instance: &Instance) -> Result<()> {
        let data = &instance.data_dir;
        self.check_data_dir(data)?;
        let meta = data.symlink_metadata().map_err(|e| Error::io(data, e))?;
        // A junction resolves elsewhere; `symlink_metadata` calls it a folder or a link depending on its kind.
        let resolved = resolve(data);
        let in_place = data
            .parent()
            .zip(data.file_name())
            .is_some_and(|(parent, name)| {
                lowercase_parts(&resolve(parent).join(name)) == lowercase_parts(&resolved)
            });
        if meta.is_dir() && in_place && self.redirected(data).is_empty() {
            return Ok(());
        }
        Err(Error::Platform(format!(
            "{} is not a plain folder (a link, or kept elsewhere by Windows); delete the instance keeping its data, and remove that folder yourself",
            data.display()
        )))
    }
}

/// `path` below `root`, without regard to case or to how either is written.
fn relative_to(path: &Path, root: &Path) -> Option<PathBuf> {
    let (path, root) = (resolve(path), resolve(root));
    if !lowercase_parts(&path).starts_with(&lowercase_parts(&root)) {
        return None;
    }
    Some(path.components().skip(root.components().count()).collect())
}

/// Launchers that were replaced while they ran, once they can go. Files of the last minute may be in use by another
/// Doppel process.
fn clean_old_launchers(dir: &Path) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let ours = entry.file_name().to_string_lossy().starts_with("launcher-");
        let idle = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|age| age.as_secs() > 60));
        if ours && idle && path.extension().is_some_and(|e| e == "old" || e == "new") {
            let _ = fs::remove_file(path);
        }
    }
}

impl Platform for WindowsPlatform {
    fn strategy(&self) -> InstanceStrategy {
        InstanceStrategy::Shortcut
    }

    fn discover_base(&self) -> Result<BaseApp> {
        Ok(self.package()?.base())
    }

    fn base_version(&self) -> Result<Version> {
        Ok(self.package()?.version)
    }

    fn validate_base(&self, path: &Path) -> Result<BaseApp> {
        // Any path inside the package will do (its executable, for example).
        path.ancestors()
            .find_map(package::from_folder)
            .filter(|package| package.path.is_dir())
            .map(|package| package.base())
            .ok_or_else(|| {
                Error::Platform(format!(
                    "{} is not an installed Claude for Windows",
                    path.display()
                ))
            })
    }

    fn base_icon(&self, base: &BaseApp) -> Result<PathBuf> {
        Ok(base
            .path
            .join("assets")
            .join("Square44x44Logo.targetsize-256.png"))
    }

    fn app_path_for(&self, apps_dir: &Path, name: &str) -> PathBuf {
        apps_dir.join(format!("{name}.{}", shortcut::EXTENSION))
    }

    fn data_layout(&self, _data_root: &Path) -> DataLayout {
        self.data.clone()
    }

    fn data_locations(&self, data_dir: &Path) -> DataLocations {
        let logical = data_dir.to_path_buf();
        let mut caches = self.redirected(data_dir);
        // Only the package that starts the instance decides; without any package, whatever is left.
        let family = self.package().ok().map(|package| package.family);
        let family = family.or_else(|| self.preferred_family.clone());
        let used = match family {
            Some(family) => caches.iter().position(|(of, _)| *of == family),
            None => (!caches.is_empty()).then_some(0),
        };
        let physical = used.map_or_else(|| logical.clone(), |index| caches.remove(index).1);
        DataLocations {
            logical,
            physical,
            elsewhere: caches.into_iter().map(|(_, path)| path).collect(),
        }
    }

    fn health(&self, instance: &Instance) -> Result<InstanceHealth> {
        let path = &instance.app_path;
        if path.symlink_metadata().is_err() {
            return Ok(InstanceHealth::MissingApp);
        }
        let link = match Self::own_link(path, instance) {
            Ok(link) => link,
            Err(why) => return Ok(InstanceHealth::Broken(why.to_string())),
        };
        let broken = if !link.target.is_file() {
            Some("the launcher is missing")
        } else if !same_app(&link.target, &self.installed_launcher()) {
            Some("the shortcut points to another launcher")
        } else if !link.icon.is_file() {
            Some("the icon is missing")
        } else {
            None
        };
        Ok(broken.map_or(InstanceHealth::Healthy, |why| {
            InstanceHealth::Broken(why.to_owned())
        }))
    }

    fn build(
        &self,
        instance: &Instance,
        options: &BuildOptions,
        progress: ProgressFn<'_>,
    ) -> Result<BuildOutcome> {
        progress(BuildStep::Validate);
        self.check_data_dir(&instance.data_dir)?;
        let base = match &options.base {
            Some(base) => base.clone(),
            None => self.discover_base()?,
        };
        let _lock = if options.lock_held {
            None
        } else {
            Some(crate::lock::acquire(&self.lock_dir, instance)?)
        };
        let target = self.app_path_for(&self.dest_dir, &instance.name);
        Self::check_replaceable(&target, instance)?;

        progress(BuildStep::Wrap);
        let launcher = self.install_launcher()?;

        progress(BuildStep::Icon);
        let icon = icon::write(instance, &self.base_icon(&base)?, &self.icons_dir())?;

        progress(BuildStep::Swap);
        fs::create_dir_all(&self.dest_dir).map_err(|e| Error::io(&self.dest_dir, e))?;
        let staged = self
            .dest_dir
            .join(format!(".doppel-{}.lnk", instance.id.simple()));
        let placed =
            shortcut::write(&staged, &Link::of(instance, &launcher, &icon)).and_then(|()| {
                // Again: the steps above take a while.
                if Self::check_replaceable(&target, instance)? {
                    fs::rename(&staged, &target).map_err(|e| Error::io(&target, e))
                } else {
                    shortcut::place_new(&staged, &target)
                }
            });
        if let Err(e) = placed {
            let _ = fs::remove_file(&staged);
            return Err(e);
        }

        progress(BuildStep::Register);
        self.notify_shell(&target);
        icon::clean(instance, &self.icons_dir(), Some(&icon));
        progress(BuildStep::Done);
        Ok(BuildOutcome {
            app_path: target,
            built_from_version: None,
            warnings: Vec::new(),
        })
    }

    fn lock_instance(&self, instance: &Instance) -> Result<Box<dyn InstanceLock>> {
        Ok(Box::new(crate::lock::acquire(&self.lock_dir, instance)?))
    }

    fn delete(&self, instance: &Instance, keep_data: bool) -> Result<Vec<String>> {
        if self.is_running(instance)? {
            return Err(Error::Platform(format!(
                "{} is running; quit it first",
                instance.name
            )));
        }
        if !keep_data && self.data_locations(&instance.data_dir).exists() {
            // The data first: if it cannot go, the instance stays whole.
            self.check_recyclable(instance)?;
            self.recycler.recycle(&instance.data_dir)?;
        }
        let warnings = self.remove_shortcut(instance)?;
        icon::clean(instance, &self.icons_dir(), None);
        Ok(warnings)
    }

    fn remove_superseded(&self, old: &Instance, new: &Instance) -> Result<Vec<String>> {
        // Both have the same data folder, launcher and icon; only the shortcut is another one. It may be running.
        if same_app(&old.app_path, &new.app_path) {
            return Ok(Vec::new());
        }
        self.remove_shortcut(old)
    }

    fn is_running(&self, instance: &Instance) -> Result<bool> {
        // Any edition of Claude may have it open, each on its own copy.
        let mut folders = self.redirected(&instance.data_dir).into_iter();
        Ok(process::is_profile_locked(&instance.data_dir)
            || folders.any(|(_, folder)| process::is_profile_locked(&folder))
            || !self.processes(instance).is_empty())
    }

    fn quit(&self, instance: &Instance, mode: QuitMode) -> Result<()> {
        process::quit(&self.processes(instance), mode, &instance.name, || {
            self.processes(instance)
        })?;
        // A process that cannot be read (an elevated one) is not listed, but holds the profile.
        if self.is_running(instance)? {
            return Err(process::cannot_quit(&instance.name));
        }
        Ok(())
    }

    fn is_official_running(&self, _base: &BaseApp) -> Result<bool> {
        Ok(!self.official_processes(None).is_empty())
    }

    fn quit_official(&self, _base: &BaseApp) -> Result<()> {
        self.quit_official_processes(None)
    }

    // The site download and the Microsoft Store edition can both be installed: the card shows and quits only the
    // edition at `base`.
    fn is_base_running(&self, base: &BaseApp) -> Result<bool> {
        Ok(!self
            .official_processes(base.package_family.as_deref())
            .is_empty())
    }

    fn quit_base(&self, base: &BaseApp) -> Result<()> {
        self.quit_official_processes(base.package_family.as_deref())
    }

    fn login_mode(&self) -> LoginMode {
        LoginMode::PasteLink
    }

    fn launch_official(&self, _base: &BaseApp) -> Result<()> {
        let package = self.package()?;
        if self.test_root.is_some() {
            // Tests never reach the installed Claude: only the fake package below the test folder.
            let exe = package.exe();
            return launch::run(&exe, &Start::official()).map_err(|e| Error::io(&exe, e));
        }
        launch::official(&self.roots.local, &package)
    }

    fn launch(&self, instance: &Instance) -> Result<()> {
        let args = [INSTANCE_FLAG.to_owned(), instance.id.to_string()];
        launch::launcher(&self.installed_launcher(), &args)
    }

    fn open_link(&self, instance: &Instance, link: &LoginLink) -> Result<()> {
        // The launcher passes on what follows the instance; nothing after `--` is a switch.
        let args =
            [INSTANCE_FLAG, &instance.id.to_string(), "--", link.reveal()].map(str::to_owned);
        launch::launcher(&self.installed_launcher(), &args)
    }

    fn signing_identities(&self) -> Result<Vec<SigningIdentity>> {
        Ok(Vec::new())
    }

    fn local_signing_status(&self) -> Result<LocalSigningStatus> {
        Ok(LocalSigningStatus::Missing)
    }
}

#[cfg(test)]
mod tests;
