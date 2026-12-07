//! The persistent store: a JSON file with the settings and the list of instances.
//!
//! Design:
//!
//! * The file has a `schema_version`; older files are migrated in memory when read
//!   ([`migrate`]), newer files are refused so a downgrade never destroys data.
//! * Writes are atomic: the new content goes to a temporary file in the same directory and is
//!   renamed over the store, so a reader never sees a partial file.
//! * Read-modify-write operations (`add`, `update`, `remove`, `set_settings`, …) hold an exclusive
//!   lock on a sidecar lock file (`fs4`) for the whole cycle, so concurrent rebuilds do not lose
//!   each other's changes. Acquiring the lock gives up after [`Store::lock_timeout`].
//! * Reads (`load`, `list`, `get`, `settings`, …) take **no lock**. Because writes are atomic
//!   renames, they always see a complete file and never wait, which is what the launcher needs.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use chrono::Utc;
use directories::BaseDirs;
use fs4::{FileExt, TryLockError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::error::{Error, Result};
use crate::model::{Instance, KeptProfile, NewInstance, Placement, Settings};
use crate::paths;
use crate::slug::{bundle_id_for, slugify, unique_slug, validate_name, validate_slug};
use crate::version::Version;

/// Schema version written by this build.
pub const SCHEMA_VERSION: u32 = 1;

/// Environment variable that points to the folder holding the store (instead of the real one).
pub const HOME_ENV: &str = "DOPPEL_HOME";

/// File name of the store inside the Doppel home folder.
pub const STORE_FILE_NAME: &str = "instances.json";

const LOCK_FILE_SUFFIX: &str = ".lock";
const DEFAULT_LOCK_TIMEOUT: Duration = Duration::from_secs(10);
const LOCK_POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The whole content of the store file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoreData {
    /// Version of the file format.
    pub schema_version: u32,
    /// Application settings.
    #[serde(default)]
    pub settings: Settings,
    /// All instances, in creation order.
    #[serde(default)]
    pub instances: Vec<Instance>,
    /// Instances that were deleted while their login and data were kept, newest last. Files written before
    /// this field existed simply have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept_profiles: Vec<KeptProfile>,
}

impl Default for StoreData {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            settings: Settings::default(),
            instances: Vec::new(),
            kept_profiles: Vec::new(),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Locations
// ---------------------------------------------------------------------------------------------

/// The folder that holds the store: `$DOPPEL_HOME` if set and not empty, otherwise the data folder
/// of the app "Doppel" (`~/Library/Application Support/Doppel` on macOS).
pub fn doppel_home() -> Result<PathBuf> {
    resolve_home(std::env::var_os(HOME_ENV))
}

/// Pure version of [`doppel_home`]: `env_value` is the value of `DOPPEL_HOME`, if any.
pub fn resolve_home(env_value: Option<OsString>) -> Result<PathBuf> {
    match env_value {
        Some(value) if !value.is_empty() => Ok(PathBuf::from(value)),
        _ => {
            let folder = if cfg!(any(target_os = "macos", windows)) {
                "Doppel"
            } else {
                "doppel"
            };
            Ok(default_data_root()?.join(folder))
        }
    }
}

/// The per-user application data folder: `~/Library/Application Support` on macOS, `%APPDATA%` on
/// Windows, `$XDG_DATA_HOME` (or `~/.local/share`) on Linux. Instance data dirs live inside it.
pub fn default_data_root() -> Result<PathBuf> {
    BaseDirs::new()
        .map(|dirs| dirs.data_dir().to_path_buf())
        .ok_or(Error::NoDataDir)
}

// ---------------------------------------------------------------------------------------------
// Migration
// ---------------------------------------------------------------------------------------------

/// Brings a parsed store file up to [`SCHEMA_VERSION`].
///
/// The hook for future format changes: add a `match` arm for the old version that rewrites the
/// JSON and increments the version. Version 0 is a file that has no `schema_version` yet (a bare
/// array of instances, or an object without settings).
pub fn migrate(mut value: Value, path: &Path) -> Result<Value> {
    let mut version = match value.get("schema_version") {
        Some(found) => found.as_u64().unwrap_or(u64::from(u32::MAX)) as u32,
        None => 0,
    };
    if version > SCHEMA_VERSION {
        return Err(Error::UnsupportedSchema {
            path: path.to_path_buf(),
            found: version,
            supported: SCHEMA_VERSION,
        });
    }
    while version < SCHEMA_VERSION {
        value = match version {
            0 => migrate_v0_to_v1(value),
            _ => unreachable!("no migration from schema version {version}"),
        };
        version += 1;
    }
    Ok(value)
}

fn migrate_v0_to_v1(value: Value) -> Value {
    let mut object = match value {
        Value::Array(instances) => {
            let mut object = serde_json::Map::new();
            object.insert("instances".to_owned(), Value::Array(instances));
            object
        }
        Value::Object(object) => object,
        other => return other, // fails later, with a precise deserialization error
    };
    object
        .entry("instances")
        .or_insert_with(|| Value::Array(Vec::new()));
    object.entry("settings").or_insert_with(|| {
        serde_json::to_value(Settings::default()).expect("default settings serialize")
    });
    object.insert("schema_version".to_owned(), Value::from(1));
    Value::Object(object)
}

// ---------------------------------------------------------------------------------------------
// Store
// ---------------------------------------------------------------------------------------------

/// Handle to a store file. Cheap to create; it holds no open file.
#[derive(Debug, Clone)]
pub struct Store {
    path: PathBuf,
    lock_timeout: Duration,
}

impl Store {
    /// A store backed by the file at `path` (it is created on the first write).
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            lock_timeout: DEFAULT_LOCK_TIMEOUT,
        }
    }

    /// A store whose file is `<dir>/instances.json`.
    #[must_use]
    pub fn in_dir(dir: impl AsRef<Path>) -> Self {
        Self::new(dir.as_ref().join(STORE_FILE_NAME))
    }

    /// The store at the location given by `DOPPEL_HOME`, or the default one. See [`doppel_home`].
    pub fn open() -> Result<Self> {
        Ok(Self::in_dir(doppel_home()?))
    }

    /// Changes how long writers wait for the lock before failing with [`Error::LockTimeout`].
    #[must_use]
    pub fn with_lock_timeout(mut self, timeout: Duration) -> Self {
        self.lock_timeout = timeout;
        self
    }

    /// How long writers wait for the lock.
    #[must_use]
    pub fn lock_timeout(&self) -> Duration {
        self.lock_timeout
    }

    /// Path of the store file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Path of the sidecar lock file.
    #[must_use]
    pub fn lock_path(&self) -> PathBuf {
        let mut name = self
            .path
            .file_name()
            .map_or_else(|| OsString::from(STORE_FILE_NAME), OsString::from);
        name.push(LOCK_FILE_SUFFIX);
        self.path.with_file_name(name)
    }

    // ---- reads (lock-free) -------------------------------------------------------------------

    /// Reads the whole store. A missing file yields the defaults (no instances, default settings).
    ///
    /// Takes no lock and never blocks, so the launcher can call it on every start.
    pub fn load(&self) -> Result<StoreData> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(StoreData::default()),
            Err(err) => return Err(Error::io(&self.path, err)),
        };
        let json_err = |source| Error::Json {
            path: self.path.clone(),
            source,
        };
        let value: Value = serde_json::from_str(&text).map_err(json_err)?;
        let value = migrate(value, &self.path)?;
        serde_json::from_value(value).map_err(json_err)
    }

    /// All instances, in creation order.
    pub fn list(&self) -> Result<Vec<Instance>> {
        Ok(self.load()?.instances)
    }

    /// The instance with this id, if any.
    pub fn get(&self, id: Uuid) -> Result<Option<Instance>> {
        Ok(self.load()?.instances.into_iter().find(|i| i.id == id))
    }

    /// Finds an instance by id (UUID), slug or name (case-insensitive), in that order.
    pub fn find(&self, key: &str) -> Result<Instance> {
        let instances = self.load()?.instances;
        let found = Uuid::parse_str(key)
            .ok()
            .and_then(|id| instances.iter().find(|i| i.id == id))
            .or_else(|| instances.iter().find(|i| i.slug == key))
            .or_else(|| {
                instances
                    .iter()
                    .find(|i| i.name.to_lowercase() == key.to_lowercase())
            });
        found
            .cloned()
            .ok_or_else(|| Error::NotFound(key.to_owned()))
    }

    /// The profiles of instances that were deleted with their login and data kept, oldest first.
    pub fn kept_profiles(&self) -> Result<Vec<KeptProfile>> {
        Ok(self.load()?.kept_profiles)
    }

    /// Finds a kept profile by id (UUID), slug or name (case-insensitive), in that order. A slug or a name that
    /// several records share is [`Error::AmbiguousKept`] (two instances can have had the same slug at different
    /// times); the id always names exactly one.
    pub fn find_kept(&self, key: &str) -> Result<KeptProfile> {
        let kept = self.load()?.kept_profiles;
        find_kept_position(&kept, key).map(|position| kept[position].clone())
    }

    /// The current settings.
    pub fn settings(&self) -> Result<Settings> {
        Ok(self.load()?.settings)
    }

    /// Instances for which `base_version` is newer than what they were built from (ignoring
    /// versions the user skipped and the `update_check` toggle).
    pub fn outdated(&self, base_version: &Version) -> Result<Vec<Instance>> {
        Ok(self
            .list()?
            .into_iter()
            .filter(|i| i.is_outdated(base_version))
            .collect())
    }

    // ---- writes (exclusive lock) -------------------------------------------------------------

    /// Registers a new instance and returns it.
    ///
    /// Enforces the maximum number of instances ([`Error::MaxInstancesReached`]) and uniqueness of
    /// the name (case-insensitive) and the slug. For [`Placement::Derived`] the slug is generated
    /// from the name (`work`, then `work-2`, …) and skips every slug of a kept profile (see
    /// [`Store::restore_kept`]) and every slug whose data directory already exists on disk (whatever its letter
    /// case), so a new instance never lands on a profile that is not in the store, such as a hand-made copy of
    /// Claude.
    pub fn add(&self, new: NewInstance) -> Result<Instance> {
        self.modify(|data| {
            let name = validate_name(&new.name)?;
            if data.instances.len() >= data.settings.effective_max_instances() {
                return Err(Error::MaxInstancesReached {
                    max: data.settings.effective_max_instances(),
                });
            }
            ensure_name_free(&data.instances, &name, None)?;

            let (slug, bundle_id, app_path, data_dir) = match new.placement {
                Placement::Derived {
                    app_path,
                    data: layout,
                } => {
                    let slug = unique_slug(&slugify(&name), |candidate| {
                        let bundle_id = bundle_id_for(candidate);
                        let data_dir = layout.data_dir(candidate);
                        data.instances.iter().any(|i| {
                            i.slug == candidate
                                || i.bundle_id.eq_ignore_ascii_case(&bundle_id)
                                || same_path_ignoring_case(&i.data_dir, &data_dir)
                        }) || data.kept_profiles.iter().any(|k| {
                            k.slug == candidate || k.bundle_id.eq_ignore_ascii_case(&bundle_id)
                        }) || exists_on_disk_ignoring_case(&data_dir)
                    });
                    let bundle_id = bundle_id_for(&slug);
                    let data_dir = layout.data_dir(&slug);
                    (slug, bundle_id, app_path, data_dir)
                }
                Placement::Adopted {
                    slug,
                    bundle_id,
                    app_path,
                    data_dir,
                } => {
                    validate_slug(&slug)?;
                    if data.instances.iter().any(|i| i.slug == slug) {
                        return Err(Error::DuplicateSlug(slug));
                    }
                    if data
                        .instances
                        .iter()
                        .any(|i| i.bundle_id.eq_ignore_ascii_case(&bundle_id))
                    {
                        return Err(Error::DuplicateBundleId(bundle_id));
                    }
                    // Never next to or inside another profile (the same folder under another spelling, a parent or a
                    // child): two instances on it would share an account, and deleting the outer one with its data
                    // would trash the other's live profile.
                    check_data_dir_free(&data.instances, &data_dir)?;
                    // A deleted instance whose data was kept still owns its identity: adopting a copy with the
                    // same slug, bundle id or folder would make the record impossible to restore.
                    check_kept_free(&data.kept_profiles, &slug, &bundle_id, &data_dir)?;
                    (slug, bundle_id, app_path, data_dir)
                }
            };

            let instance = Instance {
                id: Uuid::new_v4(),
                slug,
                name,
                bundle_id,
                app_path,
                data_dir,
                icon: new.icon,
                update_check: new
                    .update_check
                    .unwrap_or(data.settings.default_update_check),
                skipped_version: None,
                built_from_version: None,
                claude_config_dir: new.claude_config_dir,
                created_at: Utc::now(),
            };
            data.instances.push(instance.clone());
            Ok(instance)
        })
    }

    /// Changes an instance with `change` and returns the updated instance.
    ///
    /// `id`, `slug`, `bundle_id`, `data_dir` and `created_at` are immutable: if `change` alters
    /// one, nothing is saved and [`Error::ImmutableField`] is returned. A changed `name` is
    /// validated and must stay unique. If `change` returns an error, nothing is saved either.
    pub fn update(
        &self,
        id: Uuid,
        change: impl FnOnce(&mut Instance) -> Result<()>,
    ) -> Result<Instance> {
        self.modify(|data| {
            let position = data
                .instances
                .iter()
                .position(|i| i.id == id)
                .ok_or_else(|| Error::instance_not_found(id))?;
            let original = data.instances[position].clone();
            let mut updated = original.clone();
            change(&mut updated)?;

            if updated.id != original.id {
                return Err(Error::ImmutableField("id"));
            }
            if updated.slug != original.slug {
                return Err(Error::ImmutableField("slug"));
            }
            if updated.bundle_id != original.bundle_id {
                return Err(Error::ImmutableField("bundle_id"));
            }
            if updated.data_dir != original.data_dir {
                return Err(Error::ImmutableField("data_dir"));
            }
            if updated.created_at != original.created_at {
                return Err(Error::ImmutableField("created_at"));
            }
            if updated.name != original.name {
                updated.name = validate_name(&updated.name)?;
                ensure_name_free(&data.instances, &updated.name, Some(id))?;
            }

            data.instances[position] = updated.clone();
            Ok(updated)
        })
    }

    /// Removes an instance from the store and returns it. (Deleting its app and data is the job
    /// of [`Platform::delete`](crate::Platform::delete).)
    pub fn remove(&self, id: Uuid) -> Result<Instance> {
        self.modify(|data| {
            let position = data
                .instances
                .iter()
                .position(|i| i.id == id)
                .ok_or_else(|| Error::instance_not_found(id))?;
            Ok(data.instances.remove(position))
        })
    }

    /// Removes an instance like [`Store::remove`] and, in the same write, remembers it as a kept profile so it
    /// can be registered again with [`Store::restore_kept`]. Use it when the data directory stays on disk.
    ///
    /// A record that already exists for the same id or the same data directory is replaced; records of other
    /// instances are kept even when they share the slug.
    pub fn remove_keeping_profile(&self, id: Uuid) -> Result<(Instance, KeptProfile)> {
        self.modify(|data| {
            let position = data
                .instances
                .iter()
                .position(|i| i.id == id)
                .ok_or_else(|| Error::instance_not_found(id))?;
            let instance = data.instances.remove(position);
            let profile = KeptProfile::of(&instance, Utc::now());
            put_kept(&mut data.kept_profiles, profile.clone());
            Ok((instance, profile))
        })
    }

    /// Registers a kept profile as an instance again and removes the record. Returns the instance and the
    /// record that was removed (so a failed build can put it back with [`Store::abort_restore`]).
    ///
    /// The instance keeps the slug, bundle id, data directory, icon and options of the profile and its id; its
    /// app goes to `app_path_for(<name>)` and is not built yet. `name` replaces the recorded name (for example
    /// when another instance took it meanwhile). The same rules as [`Store::add`] apply: the maximum number of
    /// instances, a valid and unique name, and no other instance using the slug, bundle id or data directory.
    /// When any rule fails nothing is saved and the record stays.
    pub fn restore_kept(
        &self,
        key: &str,
        name: Option<&str>,
        app_path_for: impl FnOnce(&str) -> PathBuf,
    ) -> Result<(Instance, KeptProfile)> {
        self.modify(|data| {
            let position = find_kept_position(&data.kept_profiles, key)?;
            let profile = data.kept_profiles[position].clone();
            let name = validate_name(name.unwrap_or(&profile.name))?;
            if data.instances.len() >= data.settings.effective_max_instances() {
                return Err(Error::MaxInstancesReached {
                    max: data.settings.effective_max_instances(),
                });
            }
            ensure_name_free(&data.instances, &name, None)?;
            validate_slug(&profile.slug)?;
            if data.instances.iter().any(|i| i.slug == profile.slug) {
                return Err(Error::DuplicateSlug(profile.slug));
            }
            if data
                .instances
                .iter()
                .any(|i| i.bundle_id.eq_ignore_ascii_case(&profile.bundle_id))
            {
                return Err(Error::DuplicateBundleId(profile.bundle_id));
            }
            check_data_dir_free(&data.instances, &profile.data_dir)?;

            data.kept_profiles.remove(position);
            let id = if data.instances.iter().any(|i| i.id == profile.id) {
                Uuid::new_v4()
            } else {
                profile.id
            };
            let instance = Instance {
                id,
                slug: profile.slug.clone(),
                app_path: app_path_for(&name),
                name,
                bundle_id: profile.bundle_id.clone(),
                data_dir: profile.data_dir.clone(),
                icon: profile.icon.clone(),
                update_check: profile.update_check,
                skipped_version: None,
                built_from_version: None,
                claude_config_dir: profile.claude_config_dir.clone(),
                created_at: Utc::now(),
            };
            data.instances.push(instance.clone());
            Ok((instance, profile))
        })
    }

    /// Undoes [`Store::restore_kept`] after a failed build: removes the instance (if it is still there) and
    /// puts the profile back, in one write.
    pub fn abort_restore(&self, instance_id: Uuid, profile: KeptProfile) -> Result<()> {
        self.modify(|data| {
            data.instances.retain(|i| i.id != instance_id);
            put_kept(&mut data.kept_profiles, profile);
            Ok(())
        })
    }

    /// Drops a kept profile and returns it. Only the record goes: nothing on disk is touched.
    pub fn forget_kept(&self, key: &str) -> Result<KeptProfile> {
        self.modify(|data| {
            let position = find_kept_position(&data.kept_profiles, key)?;
            Ok(data.kept_profiles.remove(position))
        })
    }

    /// Replaces the settings after validating them.
    pub fn set_settings(&self, settings: Settings) -> Result<Settings> {
        settings.validate()?;
        self.modify(|data| {
            data.settings = settings.clone();
            Ok(settings)
        })
    }

    /// Changes the settings with `change`; the result is validated before it is saved.
    pub fn update_settings(&self, change: impl FnOnce(&mut Settings)) -> Result<Settings> {
        self.modify(|data| {
            let mut settings = data.settings.clone();
            change(&mut settings);
            settings.validate()?;
            data.settings = settings.clone();
            Ok(settings)
        })
    }

    /// Runs one read-modify-write cycle under the exclusive lock. Nothing is written when `change`
    /// fails. The file is always written at the current [`SCHEMA_VERSION`].
    fn modify<T>(&self, change: impl FnOnce(&mut StoreData) -> Result<T>) -> Result<T> {
        let _lock = self.lock_exclusive()?;
        let mut data = self.load()?;
        let output = change(&mut data)?;
        data.schema_version = SCHEMA_VERSION;
        let mut bytes = serde_json::to_vec_pretty(&data).map_err(|source| Error::Json {
            path: self.path.clone(),
            source,
        })?;
        bytes.push(b'\n');
        write_atomic(&self.path, &bytes)?;
        Ok(output)
    }

    fn lock_exclusive(&self) -> Result<LockGuard> {
        let lock_path = self.lock_path();
        if let Some(dir) = lock_path.parent() {
            fs::create_dir_all(dir).map_err(|err| Error::io(dir, err))?;
        }
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock_path)
            .map_err(|err| Error::io(&lock_path, err))?;
        let deadline = Instant::now() + self.lock_timeout;
        loop {
            match FileExt::try_lock(&file) {
                Ok(()) => return Ok(LockGuard { file }),
                Err(TryLockError::WouldBlock) => {
                    if Instant::now() >= deadline {
                        return Err(Error::LockTimeout { path: lock_path });
                    }
                    thread::sleep(LOCK_POLL_INTERVAL);
                }
                Err(TryLockError::Error(err)) => return Err(Error::io(&lock_path, err)),
            }
        }
    }
}

/// Releases the file lock when dropped.
struct LockGuard {
    file: File,
}

impl Drop for LockGuard {
    fn drop(&mut self) {
        // Closing the file releases the lock anyway; unlocking first is just explicit.
        let _ = FileExt::unlock(&self.file);
    }
}

/// Position of the kept profile that `key` names: by id (UUID), then slug, then name (case-insensitive). A slug or
/// name shared by several records is [`Error::AmbiguousKept`], never "the first one".
fn find_kept_position(kept: &[KeptProfile], key: &str) -> Result<usize> {
    if let Some(position) = Uuid::parse_str(key)
        .ok()
        .and_then(|id| kept.iter().position(|k| k.id == id))
    {
        return Ok(position);
    }
    let lowered = key.to_lowercase();
    let by_slug: Vec<usize> = (0..kept.len()).filter(|&i| kept[i].slug == key).collect();
    let by_name: Vec<usize> = (0..kept.len())
        .filter(|&i| kept[i].name.to_lowercase() == lowered)
        .collect();
    for found in [by_slug, by_name] {
        match found[..] {
            [] => {}
            [only] => return Ok(only),
            _ => {
                return Err(Error::AmbiguousKept {
                    key: key.to_owned(),
                    ids: found.iter().map(|&i| kept[i].id).collect(),
                });
            }
        }
    }
    Err(Error::NotFound(key.to_owned()))
}

/// Adds `profile`, replacing a record of the same instance (same id) or of the same profile folder (two records
/// for one folder are pointless). Records that only share a slug or a name stay apart: they are different
/// instances, told apart by their ids.
fn put_kept(kept: &mut Vec<KeptProfile>, profile: KeptProfile) {
    kept.retain(|k| k.id != profile.id && !paths::same_dir(&k.data_dir, &profile.data_dir));
    kept.push(profile);
}

/// Refuses a data directory that is, holds or lies inside the folder of a registered instance.
fn check_data_dir_free(instances: &[Instance], data_dir: &Path) -> Result<()> {
    for instance in instances {
        if paths::same_dir(&instance.data_dir, data_dir) {
            return Err(Error::DuplicateDataDir(data_dir.to_path_buf()));
        }
        if paths::overlaps(&instance.data_dir, data_dir) {
            return Err(Error::OverlappingDataDir {
                data_dir: data_dir.to_path_buf(),
                other: instance.data_dir.clone(),
            });
        }
    }
    Ok(())
}

/// Refuses an identity (slug, bundle id, data folder) that a kept profile still holds.
fn check_kept_free(
    kept: &[KeptProfile],
    slug: &str,
    bundle_id: &str,
    data_dir: &Path,
) -> Result<()> {
    for record in kept {
        let (what, value) = if record.slug == slug {
            ("slug", slug.to_owned())
        } else if record.bundle_id.eq_ignore_ascii_case(bundle_id) {
            ("bundle id", bundle_id.to_owned())
        } else if paths::overlaps(&record.data_dir, data_dir) {
            ("data directory", data_dir.display().to_string())
        } else {
            continue;
        };
        return Err(Error::KeptConflict {
            what,
            value,
            id: record.id,
        });
    }
    Ok(())
}

fn ensure_name_free(instances: &[Instance], name: &str, except: Option<Uuid>) -> Result<()> {
    let wanted = name.to_lowercase();
    if instances
        .iter()
        .any(|i| Some(i.id) != except && i.name.to_lowercase() == wanted)
    {
        return Err(Error::DuplicateName(name.to_owned()));
    }
    Ok(())
}

fn same_path_ignoring_case(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// Whether something already sits at `path`, or in its folder under a name that differs only in letter case
/// (the same folder on a case-insensitive volume such as the default APFS). Dangling symlinks count.
fn exists_on_disk_ignoring_case(path: &Path) -> bool {
    if path.symlink_metadata().is_ok() {
        return true;
    }
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return false;
    };
    let wanted = name.to_string_lossy().to_lowercase();
    fs::read_dir(parent).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|entry| entry.file_name().to_string_lossy().to_lowercase() == wanted)
    })
}

/// Writes `bytes` to `path` atomically: temp file in the same directory, flushed to disk, then
/// renamed over `path`. On failure the temp file is removed and `path` is left as it was.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir).map_err(|err| Error::io(dir, err))?;
    let file_name = path.file_name().map_or_else(
        || STORE_FILE_NAME.to_owned(),
        |n| n.to_string_lossy().into_owned(),
    );
    let tmp = dir.join(format!(".{file_name}.{}.tmp", Uuid::new_v4().simple()));

    let result = (|| -> io::Result<()> {
        let mut file = File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if let Err(err) = result {
        let _ = fs::remove_file(&tmp);
        return Err(Error::io(path, err));
    }
    // Best effort: persist the rename itself.
    #[cfg(unix)]
    if let Ok(dir_handle) = File::open(dir) {
        let _ = dir_handle.sync_all();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::NameError;
    use crate::model::{DataLayout, IconSpec, SigningChoice, palette};
    use tempfile::TempDir;

    fn temp_store() -> (TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::in_dir(dir.path());
        (dir, store)
    }

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    fn new_instance(name: &str) -> NewInstance {
        NewInstance {
            name: name.to_owned(),
            icon: IconSpec::preset(palette::WHITE_ORANGE),
            update_check: None,
            claude_config_dir: None,
            placement: Placement::Derived {
                app_path: PathBuf::from("/apps").join(format!("{name}.app")),
                data: DataLayout::new("/support"),
            },
        }
    }

    fn adopted(name: &str, slug: &str, bundle_id: &str, data_dir: &str) -> NewInstance {
        NewInstance {
            placement: Placement::Adopted {
                slug: slug.to_owned(),
                bundle_id: bundle_id.to_owned(),
                app_path: PathBuf::from("/apps").join(format!("{name}.app")),
                data_dir: PathBuf::from(data_dir),
            },
            ..new_instance(name)
        }
    }

    // ---- kept profiles ----

    fn apps() -> PathBuf {
        PathBuf::from("/apps")
    }

    fn in_apps(name: &str) -> PathBuf {
        apps().join(format!("{name}.app"))
    }

    #[test]
    fn a_kept_profile_is_recorded_only_when_asked_to() {
        let (_dir, store) = temp_store();
        let work = store.add(new_instance("Work")).unwrap();
        let play = store.add(new_instance("Play")).unwrap();

        // A plain remove (the data goes to the Trash too) leaves no record.
        store.remove(play.id).unwrap();
        assert!(store.kept_profiles().unwrap().is_empty());

        let (removed, profile) = store.remove_keeping_profile(work.id).unwrap();
        assert_eq!(removed, work);
        assert!(store.list().unwrap().is_empty());
        let kept = store.kept_profiles().unwrap();
        assert_eq!(kept, vec![profile.clone()]);
        assert_eq!(profile.id, work.id);
        assert_eq!(profile.name, "Work");
        assert_eq!(profile.slug, "work");
        assert_eq!(profile.bundle_id, work.bundle_id);
        assert_eq!(profile.data_dir, work.data_dir);
        assert_eq!(profile.icon, work.icon);
        assert_eq!(profile.update_check, work.update_check);
        assert_eq!(store.find_kept("WORK").unwrap(), profile);
        assert_eq!(store.find_kept(&work.id.to_string()).unwrap(), profile);
        assert!(matches!(store.find_kept("nope"), Err(Error::NotFound(_))));
    }

    #[test]
    fn new_instances_never_take_the_slug_of_a_kept_profile() {
        let (_dir, store) = temp_store();
        let work = store.add(new_instance("Work")).unwrap();
        store.remove_keeping_profile(work.id).unwrap();
        // Even when its data folder is not on disk any more (nothing under /support here).
        let again = store.add(new_instance("Work")).unwrap();
        assert_eq!(again.slug, "work-2");
        // Without a record the slug is free again.
        store.forget_kept("work").unwrap();
        store.remove(again.id).unwrap();
        assert_eq!(store.add(new_instance("Work")).unwrap().slug, "work");
    }

    #[test]
    fn restore_reuses_the_slug_bundle_id_and_data_dir() {
        let (_dir, store) = temp_store();
        let mut request = new_instance("Work");
        request.claude_config_dir = Some(PathBuf::from("/cfg/work"));
        request.update_check = Some(false);
        let work = store.add(request).unwrap();
        store.remove_keeping_profile(work.id).unwrap();

        let (restored, profile) = store.restore_kept("work", None, in_apps).unwrap();
        assert_eq!(profile.slug, "work");
        assert_eq!(restored.id, work.id);
        assert_eq!(restored.slug, work.slug);
        assert_eq!(restored.bundle_id, work.bundle_id);
        assert_eq!(restored.data_dir, work.data_dir);
        assert_eq!(restored.name, "Work");
        assert_eq!(restored.icon, work.icon);
        assert_eq!(restored.claude_config_dir, work.claude_config_dir);
        assert!(!restored.update_check);
        assert_eq!(restored.app_path, apps().join("Work.app"));
        assert_eq!(restored.built_from_version, None);
        assert_eq!(store.list().unwrap(), vec![restored]);
        assert!(store.kept_profiles().unwrap().is_empty());
    }

    #[test]
    fn restore_can_rename_and_enforces_the_name_rules() {
        let (_dir, store) = temp_store();
        let work = store.add(new_instance("Work")).unwrap();
        store.remove_keeping_profile(work.id).unwrap();
        store.add(new_instance("Work")).unwrap(); // takes the name (slug work-2)

        assert!(matches!(
            store.restore_kept("work", None, in_apps),
            Err(Error::DuplicateName(_))
        ));
        assert!(matches!(
            store.restore_kept("work", Some("work"), in_apps),
            Err(Error::DuplicateName(_))
        ));
        assert!(matches!(
            store.restore_kept("work", Some("Claude"), in_apps),
            Err(Error::InvalidName(NameError::Reserved))
        ));
        assert!(matches!(
            store.restore_kept("work", Some("  "), in_apps),
            Err(Error::InvalidName(NameError::Empty))
        ));
        assert_eq!(store.kept_profiles().unwrap().len(), 1, "nothing was lost");

        let (restored, _) = store
            .restore_kept("work", Some("Work old"), in_apps)
            .unwrap();
        assert_eq!(restored.name, "Work old");
        assert_eq!(
            restored.slug, "work",
            "the identity does not follow the name"
        );
        assert_eq!(restored.app_path, apps().join("Work old.app"));
    }

    #[test]
    fn restore_enforces_the_maximum_number_of_instances() {
        let (_dir, store) = temp_store();
        store.update_settings(|s| s.max_instances = 1).unwrap();
        let work = store.add(new_instance("Work")).unwrap();
        store.remove_keeping_profile(work.id).unwrap();
        store.add(new_instance("Other")).unwrap();
        assert!(matches!(
            store.restore_kept("work", None, in_apps),
            Err(Error::MaxInstancesReached { max: 1 })
        ));
        assert_eq!(store.kept_profiles().unwrap().len(), 1);
        assert_eq!(store.list().unwrap().len(), 1);
    }

    #[test]
    fn restore_refuses_an_identity_another_instance_uses() {
        let (_dir, store) = temp_store();
        let work = store
            .add(adopted("Work", "work", "com.example.work", "/d/work"))
            .unwrap();
        store.remove_keeping_profile(work.id).unwrap();

        // Adoption keeps clear of a kept identity, but a store written by an older version can hold one.
        let take = |slug: &str, bundle_id: &str, data_dir: &str| {
            raw_instance(&store, "Other", slug, bundle_id, data_dir)
        };
        let other = take("work", "com.example.other", "/d/other");
        assert!(matches!(
            store.restore_kept("work", None, in_apps),
            Err(Error::DuplicateSlug(_))
        ));
        store.remove(other.id).unwrap();

        let other = take("other", "COM.example.WORK", "/d/other");
        assert!(matches!(
            store.restore_kept("work", None, in_apps),
            Err(Error::DuplicateBundleId(_))
        ));
        store.remove(other.id).unwrap();

        take("other", "com.example.other", "/D/Work");
        assert!(matches!(
            store.restore_kept("work", None, in_apps),
            Err(Error::DuplicateDataDir(_))
        ));
        assert_eq!(store.kept_profiles().unwrap().len(), 1);
    }

    #[test]
    fn abort_restore_puts_the_profile_back() {
        let (_dir, store) = temp_store();
        let work = store.add(new_instance("Work")).unwrap();
        store.remove_keeping_profile(work.id).unwrap();
        let (restored, profile) = store.restore_kept("work", None, in_apps).unwrap();
        store.abort_restore(restored.id, profile.clone()).unwrap();
        assert!(store.list().unwrap().is_empty());
        assert_eq!(store.kept_profiles().unwrap(), vec![profile]);
    }

    #[test]
    fn forget_removes_only_the_record() {
        let (_dir, store) = temp_store();
        let work = store.add(new_instance("Work")).unwrap();
        let play = store.add(new_instance("Play")).unwrap();
        let other = store.add(new_instance("Other")).unwrap();
        store.remove_keeping_profile(work.id).unwrap();
        store.remove_keeping_profile(play.id).unwrap();

        let dropped = store.forget_kept("Work").unwrap();
        assert_eq!(dropped.slug, "work");
        let left = store.kept_profiles().unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].slug, "play");
        assert_eq!(
            store.list().unwrap(),
            vec![other],
            "instances are untouched"
        );
        assert!(matches!(store.forget_kept("work"), Err(Error::NotFound(_))));
    }

    #[test]
    fn a_second_profile_of_the_same_instance_replaces_the_first() {
        let (_dir, store) = temp_store();
        let work = store.add(new_instance("Work")).unwrap();
        store.remove_keeping_profile(work.id).unwrap();
        store.restore_kept("work", None, in_apps).unwrap();
        store.remove_keeping_profile(work.id).unwrap();
        assert_eq!(store.kept_profiles().unwrap().len(), 1);
    }

    #[test]
    fn stores_without_kept_profiles_load_and_stay_unchanged_on_disk() {
        let (_dir, store) = temp_store();
        // A file written before the field existed.
        fs::write(
            store.path(),
            r#"{"schema_version":1,"settings":{},"instances":[]}"#,
        )
        .unwrap();
        assert!(store.kept_profiles().unwrap().is_empty());
        store.add(new_instance("Work")).unwrap();
        let raw: Value = serde_json::from_str(&fs::read_to_string(store.path()).unwrap()).unwrap();
        assert!(
            raw.get("kept_profiles").is_none(),
            "an empty list is not written, so older versions see the same file"
        );

        let work = store.find("work").unwrap();
        store.remove_keeping_profile(work.id).unwrap();
        let raw: Value = serde_json::from_str(&fs::read_to_string(store.path()).unwrap()).unwrap();
        assert_eq!(raw["kept_profiles"][0]["slug"], "work");
        assert!(
            raw["kept_profiles"][0]["deleted_at"]
                .as_str()
                .unwrap()
                .contains('T')
        );
        assert_eq!(Store::new(store.path()).kept_profiles().unwrap().len(), 1);
    }

    // ---- locations ----

    #[test]
    fn doppel_home_override_wins() {
        let home = resolve_home(Some(OsString::from("/tmp/doppel-test-home"))).unwrap();
        assert_eq!(home, PathBuf::from("/tmp/doppel-test-home"));
        let store = Store::in_dir(&home);
        assert_eq!(
            store.path(),
            Path::new("/tmp/doppel-test-home").join("instances.json")
        );
    }

    #[test]
    fn default_home_is_the_doppel_data_folder() {
        for unset in [None, Some(OsString::new())] {
            let Ok(home) = resolve_home(unset) else {
                return; // no home directory in this environment
            };
            let last = home.file_name().unwrap().to_string_lossy().into_owned();
            assert!(last.eq_ignore_ascii_case("doppel"), "{home:?}");
            assert!(home.starts_with(default_data_root().unwrap()));
        }
    }

    #[test]
    fn lock_path_is_next_to_the_store() {
        let store = Store::new("/x/instances.json");
        assert_eq!(store.lock_path(), PathBuf::from("/x/instances.json.lock"));
    }

    // ---- load / round trip ----

    #[test]
    fn missing_file_loads_defaults_without_creating_it() {
        let (dir, store) = temp_store();
        let data = store.load().unwrap();
        assert_eq!(data, StoreData::default());
        assert!(store.list().unwrap().is_empty());
        assert_eq!(store.settings().unwrap(), Settings::default());
        assert!(!dir.path().join("instances.json").exists());
    }

    #[test]
    fn round_trip_in_a_temp_dir() {
        let (_dir, store) = temp_store();
        let work = store.add(new_instance("Work")).unwrap();
        let play = store.add(new_instance("Play")).unwrap();

        // A fresh handle on the same file sees the same data.
        let reopened = Store::new(store.path());
        let list = reopened.list().unwrap();
        assert_eq!(list, vec![work.clone(), play.clone()]);
        assert_eq!(reopened.get(work.id).unwrap(), Some(work.clone()));
        assert_eq!(reopened.get(Uuid::new_v4()).unwrap(), None);

        assert_eq!(work.slug, "work");
        assert_eq!(work.bundle_id, "com.anthropic.claudefordesktop.doppel.work");
        assert_eq!(work.data_dir, Path::new("/support").join("Claude-work"));
        assert!(
            work.update_check,
            "defaults to Settings::default_update_check"
        );
        assert!(work.built_from_version.is_none());
    }

    #[test]
    fn schema_version_is_written() {
        let (_dir, store) = temp_store();
        store.add(new_instance("Work")).unwrap();
        let raw: Value = serde_json::from_str(&fs::read_to_string(store.path()).unwrap()).unwrap();
        assert_eq!(raw["schema_version"], 1);
        assert_eq!(raw["settings"]["max_instances"], 10);
        assert_eq!(raw["settings"]["signing"]["kind"], "doppel_local");
        assert_eq!(raw["instances"][0]["slug"], "work");
        assert!(
            raw["instances"][0]["created_at"]
                .as_str()
                .unwrap()
                .contains('T')
        );
    }

    #[test]
    fn find_by_id_slug_or_name() {
        let (_dir, store) = temp_store();
        let work = store.add(new_instance("Work Account")).unwrap();
        assert_eq!(store.find(&work.id.to_string()).unwrap().id, work.id);
        assert_eq!(store.find("work-account").unwrap().id, work.id);
        assert_eq!(store.find("WORK account").unwrap().id, work.id);
        assert!(matches!(store.find("nope"), Err(Error::NotFound(_))));
    }

    #[test]
    fn corrupt_file_is_an_error_and_is_not_overwritten() {
        let (_dir, store) = temp_store();
        fs::write(store.path(), "{ not json").unwrap();
        assert!(matches!(store.load(), Err(Error::Json { .. })));
        assert!(matches!(
            store.add(new_instance("Work")),
            Err(Error::Json { .. })
        ));
        assert_eq!(fs::read_to_string(store.path()).unwrap(), "{ not json");
    }

    // ---- migration ----

    const V0_FIXTURE: &str = r##"{
        "instances": [{
            "id": "6f1c2d3e-4b5a-4c6d-8e7f-0a1b2c3d4e5f",
            "slug": "personal",
            "name": "Personal",
            "bundle_id": "com.anthropic.claudefordesktop.personal",
            "app_path": "/apps/Personal.app",
            "data_dir": "/support/Claude-Personal",
            "icon": {"type": "preset", "bg": "#FAF9F5", "star": "#D97757"},
            "update_check": true,
            "built_from_version": "7.37095.0",
            "created_at": "2026-01-01T00:00:00Z"
        }]
    }"##;

    #[test]
    fn migrates_a_file_without_schema_version() {
        let (_dir, store) = temp_store();
        fs::write(store.path(), V0_FIXTURE).unwrap();

        let data = store.load().unwrap();
        assert_eq!(data.schema_version, 1);
        assert_eq!(data.settings, Settings::default());
        assert_eq!(data.instances.len(), 1);
        let personal = &data.instances[0];
        assert_eq!(
            personal.bundle_id,
            "com.anthropic.claudefordesktop.personal"
        );
        assert_eq!(personal.icon, IconSpec::preset(palette::WHITE_ORANGE));
        assert_eq!(personal.built_from_version, Some(v("7.37095.0")));
        // Reading does not rewrite the file...
        assert_eq!(fs::read_to_string(store.path()).unwrap(), V0_FIXTURE);

        // ...the next write does, at the current version.
        store
            .update_settings(|s| s.default_update_check = false)
            .unwrap();
        let raw: Value = serde_json::from_str(&fs::read_to_string(store.path()).unwrap()).unwrap();
        assert_eq!(raw["schema_version"], 1);
        assert_eq!(raw["instances"][0]["slug"], "personal");
    }

    #[test]
    fn migrates_a_bare_array_of_instances() {
        let value: Value = serde_json::from_str(V0_FIXTURE).unwrap();
        let array = value["instances"].clone();
        let migrated = migrate(array, Path::new("x")).unwrap();
        let data: StoreData = serde_json::from_value(migrated).unwrap();
        assert_eq!(data.instances.len(), 1);
        assert_eq!(data.schema_version, 1);
    }

    #[test]
    fn loads_a_v1_fixture_as_is() {
        let (_dir, store) = temp_store();
        let fixture = r##"{
            "schema_version": 1,
            "settings": {
                "base_app_path": null,
                "signing": {"kind": "identity", "identity": "<identity>"},
                "max_instances": 4,
                "default_update_check": false
            },
            "instances": []
        }"##;
        fs::write(store.path(), fixture).unwrap();
        let settings = store.settings().unwrap();
        assert_eq!(settings.max_instances, 4);
        assert_eq!(
            settings.signing,
            SigningChoice::Identity("<identity>".into())
        );
        assert!(!settings.default_update_check);
    }

    #[test]
    fn refuses_a_newer_schema_and_leaves_the_file_alone() {
        let (_dir, store) = temp_store();
        let future = r#"{"schema_version": 99, "instances": []}"#;
        fs::write(store.path(), future).unwrap();
        assert!(matches!(
            store.load(),
            Err(Error::UnsupportedSchema {
                found: 99,
                supported: 1,
                ..
            })
        ));
        assert!(matches!(
            store.add(new_instance("Work")),
            Err(Error::UnsupportedSchema { .. })
        ));
        assert_eq!(fs::read_to_string(store.path()).unwrap(), future);
    }

    // ---- limits and uniqueness ----

    #[test]
    fn the_eleventh_instance_is_refused() {
        let (_dir, store) = temp_store();
        for n in 1..=10 {
            store.add(new_instance(&format!("Account {n}"))).unwrap();
        }
        let err = store.add(new_instance("Account 11")).unwrap_err();
        assert!(
            matches!(err, Error::MaxInstancesReached { max: 10 }),
            "{err}"
        );
        assert_eq!(store.list().unwrap().len(), 10);
    }

    #[test]
    fn max_instances_setting_is_enforced_and_capped() {
        let (_dir, store) = temp_store();
        store.update_settings(|s| s.max_instances = 2).unwrap();
        store.add(new_instance("A")).unwrap();
        store.add(new_instance("B")).unwrap();
        assert!(matches!(
            store.add(new_instance("C")),
            Err(Error::MaxInstancesReached { max: 2 })
        ));
        // Values above the ceiling or below 1 cannot be saved.
        for bad in [0, 11] {
            assert!(matches!(
                store.update_settings(|s| s.max_instances = bad),
                Err(Error::InvalidSetting { .. })
            ));
        }
        assert_eq!(store.settings().unwrap().max_instances, 2);
    }

    #[test]
    fn names_are_unique_case_insensitively() {
        let (_dir, store) = temp_store();
        store.add(new_instance("Work")).unwrap();
        for dup in ["Work", "work", "WORK", "  work "] {
            assert!(
                matches!(store.add(new_instance(dup)), Err(Error::DuplicateName(_))),
                "{dup:?}"
            );
        }
        assert_eq!(store.list().unwrap().len(), 1);
    }

    #[test]
    fn invalid_names_are_refused() {
        let (_dir, store) = temp_store();
        assert!(matches!(
            store.add(new_instance("Claude")),
            Err(Error::InvalidName(NameError::Reserved))
        ));
        assert!(matches!(
            store.add(new_instance("a/b")),
            Err(Error::InvalidName(NameError::ForbiddenChar('/')))
        ));
        assert!(store.list().unwrap().is_empty());
    }

    #[test]
    fn colliding_slugs_get_a_counter() {
        let (_dir, store) = temp_store();
        let a = store.add(new_instance("Café")).unwrap();
        let b = store.add(new_instance("Cafe!")).unwrap();
        let c = store.add(new_instance("café&")).unwrap();
        assert_eq!(a.slug, "cafe");
        assert_eq!(b.slug, "cafe-2");
        assert_eq!(c.slug, "cafe-3");
        assert_eq!(c.data_dir, Path::new("/support").join("Claude-cafe-3"));
        assert_eq!(c.bundle_id, "com.anthropic.claudefordesktop.doppel.cafe-3");
    }

    fn derived_in(name: &str, data_root: &Path) -> NewInstance {
        NewInstance {
            placement: Placement::Derived {
                app_path: PathBuf::from("/apps").join(format!("{name}.app")),
                data: DataLayout::new(data_root),
            },
            ..new_instance(name)
        }
    }

    #[test]
    fn a_derived_slug_never_reuses_a_profile_that_already_exists_on_disk() {
        let (_dir, store) = temp_store();
        let root = tempfile::tempdir().unwrap();
        // A legacy copy that is not in the store already uses `Claude-Personal`; the new instance is called
        // "Personal", whose slug-derived folder `Claude-personal` is the same folder on a case-insensitive volume.
        fs::create_dir(root.path().join("Claude-Personal")).unwrap();
        let made = store.add(derived_in("Personal", root.path())).unwrap();
        assert_eq!(made.slug, "personal-2");
        assert_eq!(made.data_dir, root.path().join("Claude-personal-2"));
        assert!(!made.data_dir.exists());
        // The next one skips both taken folders again.
        fs::create_dir(&made.data_dir).unwrap();
        let next = store.add(derived_in("PERSONAL!", root.path())).unwrap();
        assert_eq!(next.slug, "personal-3");
    }

    #[test]
    fn a_derived_data_dir_follows_the_layout() {
        let (_dir, store) = temp_store();
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("Claude-work")).unwrap();
        fs::create_dir(root.path().join("Doppel-other")).unwrap();
        let add = |name: &str| {
            let mut request = derived_in(name, root.path());
            request.placement = Placement::Derived {
                app_path: in_apps(name),
                data: DataLayout::new(root.path()).with_prefix("Doppel-"),
            };
            store.add(request).unwrap()
        };
        // Only a folder of the same layout takes the slug.
        assert_eq!(add("Work").data_dir, root.path().join("Doppel-work"));
        assert_eq!(add("Other").data_dir, root.path().join("Doppel-other-2"));
    }

    #[test]
    fn restore_asks_the_caller_where_the_app_goes() {
        let (_dir, store) = temp_store();
        let work = store.add(new_instance("Work")).unwrap();
        store.remove_keeping_profile(work.id).unwrap();
        let in_menu = |name: &str| apps().join(format!("{name}.lnk"));
        let (restored, _) = store
            .restore_kept("work", Some("  Desk "), in_menu)
            .unwrap();
        assert_eq!(restored.app_path, apps().join("Desk.lnk"));
    }

    #[test]
    fn a_derived_slug_skips_an_exact_match_and_a_dangling_symlink_on_disk() {
        let (_dir, store) = temp_store();
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("Claude-work")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/nonexistent/x", root.path().join("Claude-work-2")).unwrap();
        let made = store.add(derived_in("Work", root.path())).unwrap();
        assert_eq!(
            made.slug,
            if cfg!(unix) { "work-3" } else { "work-2" },
            "{made:?}"
        );
    }

    #[test]
    fn update_check_default_comes_from_settings() {
        let (_dir, store) = temp_store();
        store
            .update_settings(|s| s.default_update_check = false)
            .unwrap();
        let off = store.add(new_instance("A")).unwrap();
        let on = store
            .add(NewInstance {
                update_check: Some(true),
                ..new_instance("B")
            })
            .unwrap();
        assert!(!off.update_check);
        assert!(on.update_check);
    }

    // ---- adoption ----

    #[test]
    fn adopted_instance_keeps_its_identity() {
        let (_dir, store) = temp_store();
        let personal = store
            .add(adopted(
                "Personal",
                "personal",
                "com.anthropic.claudefordesktop.personal",
                "/support/Claude-Personal",
            ))
            .unwrap();
        assert_eq!(personal.slug, "personal");
        assert_eq!(
            personal.bundle_id,
            "com.anthropic.claudefordesktop.personal"
        );
        assert_eq!(personal.data_dir, PathBuf::from("/support/Claude-Personal"));

        // A new instance that would also be "personal" gets another slug and its own data dir.
        let other = store.add(new_instance("Personal!")).unwrap();
        assert_eq!(other.slug, "personal-2");
        assert_ne!(other.data_dir, personal.data_dir);
    }

    #[test]
    fn adopted_instance_must_not_collide() {
        let (_dir, store) = temp_store();
        store
            .add(adopted(
                "One",
                "one",
                "com.example.one",
                "/support/Claude-One",
            ))
            .unwrap();
        assert!(matches!(
            store.add(adopted(
                "Two",
                "one",
                "com.example.two",
                "/support/Claude-Two"
            )),
            Err(Error::DuplicateSlug(_))
        ));
        assert!(matches!(
            store.add(adopted(
                "Two",
                "two",
                "COM.EXAMPLE.ONE",
                "/support/Claude-Two"
            )),
            Err(Error::DuplicateBundleId(_))
        ));
        assert!(matches!(
            store.add(adopted(
                "Two",
                "two",
                "com.example.two",
                "/support/claude-one"
            )),
            Err(Error::DuplicateDataDir(_))
        ));
        assert!(matches!(
            store.add(adopted(
                "Two",
                "Not A Slug",
                "com.example.two",
                "/support/x"
            )),
            Err(Error::InvalidSlug(_))
        ));
        assert_eq!(store.list().unwrap().len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn adoption_refuses_a_profile_reached_through_a_symlinked_parent() {
        let (dir, store) = temp_store();
        let real = dir.path().join("real");
        fs::create_dir_all(real.join("Claude-One")).unwrap();
        let alias = dir.path().join("alias");
        std::os::unix::fs::symlink(&real, &alias).unwrap();
        let data_dir = |parent: &Path, leaf: &str| parent.join(leaf).to_string_lossy().into_owned();

        store
            .add(adopted(
                "One",
                "one",
                "com.example.one",
                &data_dir(&real, "Claude-One"),
            ))
            .unwrap();
        // Another legacy app (own slug, own bundle id) whose wrapper reaches the same profile through the alias.
        assert!(matches!(
            store.add(adopted(
                "Two",
                "two",
                "com.example.two",
                &data_dir(&alias, "Claude-One")
            )),
            Err(Error::DuplicateDataDir(_))
        ));
        // Same alias plus another letter case.
        assert!(matches!(
            store.add(adopted(
                "Two",
                "two",
                "com.example.two",
                &data_dir(&alias, "claude-one")
            )),
            Err(Error::DuplicateDataDir(_))
        ));
        // A different profile behind the same alias is fine.
        store
            .add(adopted(
                "Two",
                "two",
                "com.example.two",
                &data_dir(&alias, "Claude-Two"),
            ))
            .unwrap();
        assert_eq!(store.list().unwrap().len(), 2);
    }

    #[test]
    fn adoption_refuses_a_profile_in_another_letter_case_of_its_parent() {
        let (dir, store) = temp_store();
        let data_dir = |parent: &str| dir.path().join(parent).join("Claude-One");
        let path_text = |path: PathBuf| path.to_string_lossy().into_owned();
        store
            .add(adopted(
                "One",
                "one",
                "com.example.one",
                &path_text(data_dir("Support")),
            ))
            .unwrap();
        assert!(matches!(
            store.add(adopted(
                "Two",
                "two",
                "com.example.two",
                &path_text(data_dir("SUPPORT"))
            )),
            Err(Error::DuplicateDataDir(_))
        ));
    }

    // ---- review 3: kept profiles with a shared slug, overlapping data folders ----

    /// Registers an instance behind the back of the adoption checks, as stores written by older versions can
    /// hold: two instances that were deleted one after the other may share a slug.
    fn raw_instance(
        store: &Store,
        name: &str,
        slug: &str,
        bundle_id: &str,
        data_dir: &str,
    ) -> Instance {
        let mut instance = store.add(new_instance(name)).unwrap();
        store
            .modify(|data| {
                let stored = data.instances.last_mut().unwrap();
                stored.slug = slug.to_owned();
                stored.bundle_id = bundle_id.to_owned();
                stored.data_dir = PathBuf::from(data_dir);
                instance = stored.clone();
                Ok(())
            })
            .unwrap();
        instance
    }

    #[test]
    fn kept_profiles_that_share_a_slug_are_both_kept() {
        let (_dir, store) = temp_store();
        let one = raw_instance(&store, "One", "same", "com.example.one", "/d/one");
        let two = raw_instance(&store, "Two", "same", "com.example.two", "/d/two");
        store.remove_keeping_profile(one.id).unwrap();
        store.remove_keeping_profile(two.id).unwrap();
        let kept = store.kept_profiles().unwrap();
        assert_eq!(kept.len(), 2, "{kept:?}");

        // The same instance deleted twice, or two records of the very same folder, are still one record.
        let again = raw_instance(&store, "One", "other", "com.example.o", "/D/ONE");
        store.remove_keeping_profile(again.id).unwrap();
        assert_eq!(store.kept_profiles().unwrap().len(), 2);
    }

    #[test]
    fn a_name_or_slug_that_matches_several_kept_profiles_is_ambiguous_and_the_id_picks_one() {
        let (_dir, store) = temp_store();
        let one = raw_instance(&store, "One", "same", "com.example.one", "/d/one");
        let two = raw_instance(&store, "Two", "same", "com.example.two", "/d/two");
        store.remove_keeping_profile(one.id).unwrap();
        store.remove_keeping_profile(two.id).unwrap();

        for lookup in [
            store.find_kept("same").map(|_| ()),
            store.forget_kept("same").map(|_| ()),
            store.restore_kept("same", None, in_apps).map(|_| ()),
        ] {
            let message = lookup.unwrap_err().to_string();
            assert!(message.contains("more than one"), "{message}");
            assert!(message.contains(&one.id.to_string()), "{message}");
            assert!(message.contains(&two.id.to_string()), "{message}");
        }
        assert_eq!(store.kept_profiles().unwrap().len(), 2, "nothing changed");
        assert!(store.list().unwrap().is_empty());

        // The id is exact.
        assert_eq!(store.find_kept(&two.id.to_string()).unwrap().name, "Two");
        let (restored, _) = store
            .restore_kept(&one.id.to_string(), None, in_apps)
            .unwrap();
        assert_eq!(restored.id, one.id);
        assert_eq!(restored.data_dir, PathBuf::from("/d/one"));
        // The other record is still there and now simply conflicts with the registered slug.
        assert_eq!(store.kept_profiles().unwrap().len(), 1);
        assert!(matches!(
            store.restore_kept(&two.id.to_string(), None, in_apps),
            Err(Error::DuplicateSlug(_))
        ));
        assert_eq!(store.forget_kept(&two.id.to_string()).unwrap().name, "Two");
    }

    #[test]
    fn adoption_refuses_the_slug_or_bundle_id_of_a_kept_profile() {
        let (_dir, store) = temp_store();
        let work = store
            .add(adopted("Work", "work", "com.example.work", "/d/work"))
            .unwrap();
        store.remove_keeping_profile(work.id).unwrap();

        let err = store
            .add(adopted("Legacy", "work", "com.example.legacy", "/d/legacy"))
            .unwrap_err();
        assert!(err.to_string().contains("kept"), "{err}");
        assert!(err.to_string().contains(&work.id.to_string()), "{err}");
        let err = store
            .add(adopted("Legacy", "legacy", "COM.example.WORK", "/d/legacy"))
            .unwrap_err();
        assert!(err.to_string().contains("kept"), "{err}");
        let err = store
            .add(adopted("Legacy", "legacy", "com.example.legacy", "/D/Work"))
            .unwrap_err();
        assert!(err.to_string().contains("kept"), "{err}");
        assert!(store.list().unwrap().is_empty());

        // Once the record is forgotten the legacy copy can be adopted.
        store.forget_kept(&work.id.to_string()).unwrap();
        store
            .add(adopted("Legacy", "work", "com.example.work", "/d/work"))
            .unwrap();
    }

    #[test]
    fn a_data_folder_inside_or_around_another_profile_is_refused() {
        let (_dir, store) = temp_store();
        store
            .add(adopted(
                "Parent",
                "parent",
                "com.example.parent",
                "/d/Profiles",
            ))
            .unwrap();
        for (slug, dir) in [("child", "/d/profiles/Claude-child"), ("up", "/d")] {
            let err = store
                .add(adopted("Other", slug, "com.example.other", dir))
                .unwrap_err();
            assert!(matches!(err, Error::OverlappingDataDir { .. }), "{err}");
        }
        // Unrelated siblings are fine, even with a shared name prefix.
        store
            .add(adopted(
                "Sibling",
                "sibling",
                "com.example.sibling",
                "/d/Profiles-2",
            ))
            .unwrap();
    }

    #[test]
    fn restore_refuses_a_data_folder_that_overlaps_a_registered_one() {
        let (_dir, store) = temp_store();
        let child = store
            .add(adopted("Child", "child", "com.example.child", "/d/p/child"))
            .unwrap();
        store.remove_keeping_profile(child.id).unwrap();
        // Another instance took the parent folder meanwhile (only an older store can hold that; see above).
        raw_instance(&store, "Parent", "parent", "com.example.parent", "/d/p");
        let err = store
            .restore_kept(&child.id.to_string(), None, in_apps)
            .unwrap_err();
        assert!(matches!(err, Error::OverlappingDataDir { .. }), "{err}");
        assert_eq!(store.kept_profiles().unwrap().len(), 1, "the record stays");
        assert_eq!(store.list().unwrap().len(), 1);
    }

    // ---- update / remove ----

    #[test]
    fn update_changes_mutable_fields() {
        let (_dir, store) = temp_store();
        let work = store.add(new_instance("Work")).unwrap();
        let updated = store
            .update(work.id, |i| {
                i.name = "  Office ".into();
                i.app_path = "/apps/Office.app".into();
                i.update_check = false;
                i.built_from_version = Some(v("7.37100.0"));
                i.skipped_version = Some(v("7.37200.0"));
                i.claude_config_dir = Some("~/.claude-work".into());
                Ok(())
            })
            .unwrap();
        assert_eq!(updated.name, "Office");
        assert_eq!(store.get(work.id).unwrap().unwrap(), updated);
        // Renaming left the identity alone.
        assert_eq!(updated.slug, "work");
        assert_eq!(updated.bundle_id, work.bundle_id);
        assert_eq!(updated.data_dir, work.data_dir);
    }

    #[test]
    fn update_refuses_to_change_immutable_fields() {
        let (_dir, store) = temp_store();
        let work = store.add(new_instance("Work")).unwrap();
        type Change = fn(&mut Instance);
        let cases: [(&str, Change); 5] = [
            ("id", |i| i.id = Uuid::new_v4()),
            ("slug", |i| i.slug = "other".into()),
            ("bundle_id", |i| i.bundle_id = "com.example.other".into()),
            ("data_dir", |i| i.data_dir = "/elsewhere".into()),
            ("created_at", |i| {
                i.created_at = Utc::now() + chrono::Duration::days(1)
            }),
        ];
        for (field, mutate) in cases {
            let err = store
                .update(work.id, |i| {
                    mutate(i);
                    Ok(())
                })
                .unwrap_err();
            assert!(
                matches!(err, Error::ImmutableField(f) if f == field),
                "{field}: {err}"
            );
        }
        assert_eq!(store.get(work.id).unwrap().unwrap(), work);
    }

    #[test]
    fn update_validates_renames() {
        let (_dir, store) = temp_store();
        let work = store.add(new_instance("Work")).unwrap();
        store.add(new_instance("Play")).unwrap();
        assert!(matches!(
            store.update(work.id, |i| {
                i.name = "play".into();
                Ok(())
            }),
            Err(Error::DuplicateName(_))
        ));
        assert!(matches!(
            store.update(work.id, |i| {
                i.name = "Claude".into();
                Ok(())
            }),
            Err(Error::InvalidName(NameError::Reserved))
        ));
        // Changing only the case of its own name is fine.
        let renamed = store
            .update(work.id, |i| {
                i.name = "WORK".into();
                Ok(())
            })
            .unwrap();
        assert_eq!(renamed.name, "WORK");
    }

    #[test]
    fn failed_update_saves_nothing() {
        let (_dir, store) = temp_store();
        let work = store.add(new_instance("Work")).unwrap();
        let err = store
            .update(work.id, |i| {
                i.update_check = false;
                Err(Error::Platform("boom".into()))
            })
            .unwrap_err();
        assert!(matches!(err, Error::Platform(_)));
        assert!(store.get(work.id).unwrap().unwrap().update_check);
        assert!(matches!(
            store.update(Uuid::new_v4(), |_| Ok(())),
            Err(Error::NotFound(_))
        ));
    }

    #[test]
    fn remove_frees_the_name_and_the_slot() {
        let (_dir, store) = temp_store();
        let work = store.add(new_instance("Work")).unwrap();
        let removed = store.remove(work.id).unwrap();
        assert_eq!(removed, work);
        assert!(store.list().unwrap().is_empty());
        assert!(matches!(store.remove(work.id), Err(Error::NotFound(_))));
        let again = store.add(new_instance("Work")).unwrap();
        assert_eq!(again.slug, "work");
        assert_ne!(again.id, work.id);
    }

    // ---- settings ----

    #[test]
    fn settings_round_trip() {
        let (_dir, store) = temp_store();
        let settings = Settings {
            base_app_path: Some("/apps/Claude.app".into()),
            resolved_base_app_path: Some("/home/u/Applications/Claude.app".into()),
            base_package_family: Some("Claude_x".into()),
            signing: SigningChoice::AdHoc,
            max_instances: 3,
            default_update_check: false,
            check_app_updates: false,
        };
        store.set_settings(settings.clone()).unwrap();
        assert_eq!(Store::new(store.path()).settings().unwrap(), settings);
        assert!(matches!(
            store.set_settings(Settings {
                max_instances: 11,
                ..Settings::default()
            }),
            Err(Error::InvalidSetting { .. })
        ));
        assert_eq!(store.settings().unwrap(), settings);
    }

    // ---- outdated ----

    #[test]
    fn outdated_lists_instances_respecting_skipped_versions() {
        let (_dir, store) = temp_store();
        let a = store.add(new_instance("A")).unwrap();
        let b = store.add(new_instance("B")).unwrap();
        let c = store.add(new_instance("C")).unwrap();
        for id in [a.id, b.id, c.id] {
            store
                .update(id, |i| {
                    i.built_from_version = Some(v("7.37095.0"));
                    Ok(())
                })
                .unwrap();
        }
        store
            .update(b.id, |i| {
                i.skipped_version = Some(v("7.37100.0"));
                Ok(())
            })
            .unwrap();
        store
            .update(c.id, |i| {
                i.built_from_version = Some(v("7.37100.0"));
                Ok(())
            })
            .unwrap();

        let outdated = store.outdated(&v("7.37100.0")).unwrap();
        let ids: Vec<_> = outdated.iter().map(|i| i.id).collect();
        assert_eq!(ids, vec![a.id], "B skipped it, C is up to date");

        let ids: Vec<_> = store
            .outdated(&v("7.37200.0"))
            .unwrap()
            .iter()
            .map(|i| i.id)
            .collect();
        assert_eq!(
            ids,
            vec![a.id, b.id, c.id],
            "a newer release is offered again"
        );
    }

    // ---- atomic write and locking ----

    fn dir_entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn atomic_write_replaces_the_content_and_leaves_no_temp_files() {
        let (dir, store) = temp_store();
        store.add(new_instance("Work")).unwrap();
        store.add(new_instance("Play")).unwrap();
        assert_eq!(
            dir_entries(dir.path()),
            vec!["instances.json", "instances.json.lock"]
        );
        let text = fs::read_to_string(store.path()).unwrap();
        assert!(text.ends_with("}\n"));
        let data: StoreData = serde_json::from_str(&text).unwrap();
        assert_eq!(data.instances.len(), 2);

        write_atomic(store.path(), b"replaced").unwrap();
        assert_eq!(fs::read(store.path()).unwrap(), b"replaced");
        assert_eq!(dir_entries(dir.path()).len(), 2);
    }

    #[test]
    fn failed_atomic_write_cleans_up_its_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        // The target is a non-empty directory, so the final rename must fail.
        let target = dir.path().join("instances.json");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("keep"), "x").unwrap();

        assert!(matches!(
            write_atomic(&target, b"data"),
            Err(Error::Io { .. })
        ));
        assert_eq!(dir_entries(dir.path()), vec!["instances.json"]);
        assert!(target.join("keep").exists());
    }

    #[test]
    fn writers_time_out_when_the_lock_is_held() {
        let (_dir, store) = temp_store();
        let store = store.with_lock_timeout(Duration::from_millis(100));
        let holder = store.lock_exclusive().unwrap();
        let started = Instant::now();
        let err = store.add(new_instance("Work")).unwrap_err();
        assert!(matches!(err, Error::LockTimeout { .. }), "{err}");
        assert!(started.elapsed() >= Duration::from_millis(100));

        // Readers are not blocked by the lock.
        assert!(store.list().unwrap().is_empty());

        drop(holder);
        store.add(new_instance("Work")).unwrap();
    }

    #[test]
    fn concurrent_writers_do_not_lose_updates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("instances.json");
        let threads: Vec<_> = (0..6)
            .map(|n| {
                let path = path.clone();
                thread::spawn(move || {
                    let store = Store::new(path);
                    store.add(new_instance(&format!("Account {n}"))).unwrap();
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        let list = Store::new(&path).list().unwrap();
        assert_eq!(list.len(), 6);
        let mut slugs: Vec<_> = list.iter().map(|i| i.slug.clone()).collect();
        slugs.sort();
        slugs.dedup();
        assert_eq!(slugs.len(), 6);
    }
}
