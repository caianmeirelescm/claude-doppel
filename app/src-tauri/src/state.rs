//! Shared state of the app: how to open a [`Context`], the "one build at a time" lock and the icon cache.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use doppel_cli::{Context, Options};
use doppel_icons::RgbaImage;

use crate::error::{ApiError, ApiResult};
use crate::updater::PendingUpdate;

/// Opens a fresh [`Context`] (store, backend, folders). Called for every command, so a changed setting (the base
/// app path) takes effect on the next call.
pub type ContextFactory = Arc<dyn Fn() -> ApiResult<Context> + Send + Sync>;

/// The shared state; cheap to clone.
#[derive(Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

struct Inner {
    make_context: ContextFactory,
    busy: Arc<AtomicBool>,
    icons: BaseIconCache,
    update: Mutex<Option<PendingUpdate>>,
}

impl AppState {
    /// A state that opens contexts with `make_context`.
    pub fn new(make_context: ContextFactory) -> Self {
        Self {
            inner: Arc::new(Inner {
                make_context,
                busy: Arc::new(AtomicBool::new(false)),
                icons: BaseIconCache::default(),
                update: Mutex::new(None),
            }),
        }
    }

    /// The state of the real app: the real store, `/Applications`, and the launcher that ships inside this app.
    pub fn for_system() -> Self {
        Self::new(Arc::new(|| {
            let options = Options {
                launcher: sidecar_path(doppel_cli::backend::LAUNCHER_FILE_NAME),
                ..Options::default()
            };
            Context::open(options).map_err(ApiError::from)
        }))
    }

    /// Opens a context.
    pub fn context(&self) -> ApiResult<Context> {
        (self.inner.make_context)()
    }

    /// Takes the build lock, or fails with `busy`. The lock is released when the guard is dropped.
    pub fn try_busy(&self) -> ApiResult<BusyGuard> {
        if self.inner.busy.swap(true, Ordering::AcqRel) {
            return Err(ApiError::busy());
        }
        Ok(BusyGuard(self.inner.busy.clone()))
    }

    /// Remembers what the last update check found (`None`: nothing to install).
    pub fn set_pending_update(&self, pending: Option<PendingUpdate>) {
        *self
            .inner
            .update
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = pending;
    }

    /// What the last update check found to install, if anything.
    #[must_use]
    pub fn pending_update(&self) -> Option<PendingUpdate> {
        self.inner
            .update
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The cache of the base app icon.
    #[must_use]
    pub fn base_icons(&self) -> &BaseIconCache {
        &self.inner.icons
    }
}

/// Proof that this holder is the only build running. Dropping it frees the lock.
#[derive(Debug)]
pub struct BusyGuard(Arc<AtomicBool>);

impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// A sidecar binary that ships next to the app's own executable (`Doppel for Claude.app/Contents/MacOS/`), if it
/// is there. In `tauri dev` it is usually not; the backend then looks in its own default places.
#[must_use]
pub fn sidecar_path(name: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let path = exe.parent()?.join(file);
    path.is_file().then_some(path)
}

/// The decoded icon of the base app, kept so that the live preview does not decode an `.icns` per keystroke.
#[derive(Default)]
pub struct BaseIconCache {
    slot: Mutex<Option<CachedIcon>>,
}

struct CachedIcon {
    path: PathBuf,
    modified: Option<SystemTime>,
    image: Arc<RgbaImage>,
}

impl BaseIconCache {
    /// The decoded icon at `path`, loading it when it is not cached or the file changed.
    pub fn get(&self, path: &Path) -> ApiResult<Arc<RgbaImage>> {
        let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        let mut slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(cached) = slot.as_ref() {
            if cached.path == path && cached.modified == modified {
                return Ok(cached.image.clone());
            }
        }
        let image = doppel_icons::load_base_icon(path).map_err(|e| {
            ApiError::failed(format!(
                "cannot read the Claude app icon {}: {e}",
                path.display()
            ))
        })?;
        let image = Arc::new(image);
        *slot = Some(CachedIcon {
            path: path.to_path_buf(),
            modified,
            image: image.clone(),
        });
        Ok(image)
    }

    /// Whether an icon is cached (for tests).
    #[must_use]
    pub fn is_loaded(&self) -> bool {
        self.slot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }
}
