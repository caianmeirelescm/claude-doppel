//! Moving a folder to the Recycle Bin, and only there: never deleting it for good.

use std::fmt::Debug;
use std::path::{Path, PathBuf};

use doppel_core::{Error, Result};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{
    FOF_NO_UI, FOF_WANTNUKEWARNING, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation,
    IFileOperation, IShellItem, SHCreateItemFromParsingName,
};
use windows::core::HSTRING;

use super::shortcut::with_com;

/// Something that takes folders away in a way the user can undo.
pub trait Recycler: Debug + Send + Sync {
    /// Moves `path` away.
    ///
    /// # Errors
    /// When it cannot be moved; it is then still in place.
    fn recycle(&self, path: &Path) -> Result<()>;
}

/// The Recycle Bin.
#[derive(Debug, Clone, Copy, Default)]
pub struct RecycleBin;

impl Recycler for RecycleBin {
    fn recycle(&self, path: &Path) -> Result<()> {
        let aborted = with_com(|| {
            // SAFETY: plain COM use on a thread with COM initialized; the string outlives its call.
            unsafe {
                let operation: IFileOperation =
                    CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
                // No dialogs; with FOF_WANTNUKEWARNING an item that cannot be recycled is not deleted for good.
                operation.SetOperationFlags(
                    FOF_NO_UI | FOF_WANTNUKEWARNING | FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE,
                )?;
                let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
                operation.DeleteItem(&item, None)?;
                operation.PerformOperations()?;
                Ok(operation.GetAnyOperationsAborted()?.as_bool())
            }
        })
        .map_err(|e| refused(path, &e.to_string()))?;
        if aborted || path.symlink_metadata().is_ok() {
            return Err(refused(path, "Windows did not accept it"));
        }
        Ok(())
    }
}

fn refused(path: &Path, why: &str) -> Error {
    Error::Platform(format!(
        "cannot move {} to the Recycle Bin: {why}",
        path.display()
    ))
}

/// Moves things into a folder instead (tests).
#[derive(Debug, Clone)]
pub struct MoveToDir(pub PathBuf);

impl Recycler for MoveToDir {
    fn recycle(&self, path: &Path) -> Result<()> {
        std::fs::create_dir_all(&self.0).map_err(|e| Error::io(&self.0, e))?;
        let target = self.0.join(path.file_name().unwrap_or_default());
        std::fs::rename(path, &target).map_err(|e| Error::io(path, e))
    }
}
