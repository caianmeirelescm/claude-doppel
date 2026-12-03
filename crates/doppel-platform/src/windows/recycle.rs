//! Moving a folder to the Recycle Bin, and only there: never deleting it for good.

use std::fmt::Debug;
use std::path::{Path, PathBuf};

use doppel_core::{Error, Result};
use windows::Win32::Foundation::E_ABORT;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{
    FOF_ALLOWUNDO, FOF_NO_UI, FOF_WANTNUKEWARNING, FOFX_ADDUNDORECORD, FOFX_EARLYFAILURE,
    FOFX_RECYCLEONDELETE, FileOperation, IFileOperation, IFileOperationProgressSink,
    IFileOperationProgressSink_Impl, IShellItem, SHCreateItemFromParsingName,
    TSF_DELETE_RECYCLE_IF_POSSIBLE,
};
use windows::core::{HRESULT, HSTRING, PCWSTR, Ref, Result as Com, implement};

use super::shortcut::with_com;

type Item<'a> = Ref<'a, IShellItem>;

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

/// Stops a deletion that would not go through the Recycle Bin.
#[implement(IFileOperationProgressSink)]
struct OnlyRecycle;

#[allow(clippy::too_many_arguments)]
impl IFileOperationProgressSink_Impl for OnlyRecycle_Impl {
    fn StartOperations(&self) -> Com<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Com<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Item<'_>, _: &PCWSTR) -> Com<()> {
        Ok(())
    }
    fn PostRenameItem(&self, _: u32, _: Item<'_>, _: &PCWSTR, _: HRESULT, _: Item<'_>) -> Com<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Item<'_>, _: Item<'_>, _: &PCWSTR) -> Com<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        _: Item<'_>,
        _: Item<'_>,
        _: &PCWSTR,
        _: HRESULT,
        _: Item<'_>,
    ) -> Com<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Item<'_>, _: Item<'_>, _: &PCWSTR) -> Com<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Item<'_>,
        _: Item<'_>,
        _: &PCWSTR,
        _: HRESULT,
        _: Item<'_>,
    ) -> Com<()> {
        Ok(())
    }
    fn PreDeleteItem(&self, flags: u32, _: Item<'_>) -> Com<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            return Err(E_ABORT.into());
        }
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, _: Item<'_>, _: HRESULT, _: Item<'_>) -> Com<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Item<'_>, _: &PCWSTR) -> Com<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Item<'_>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Item<'_>,
    ) -> Com<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> Com<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> Com<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Com<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Com<()> {
        Ok(())
    }
}

impl Recycler for RecycleBin {
    fn recycle(&self, path: &Path) -> Result<()> {
        let aborted = with_com(|| {
            // SAFETY: plain COM use on a thread with COM initialized; the string outlives its call.
            unsafe {
                let operation: IFileOperation =
                    CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
                // No dialogs. The flags alone may delete for good what the bin does not take; the sink refuses that.
                operation.SetOperationFlags(
                    FOF_NO_UI
                        | FOF_ALLOWUNDO
                        | FOF_WANTNUKEWARNING
                        | FOFX_RECYCLEONDELETE
                        | FOFX_ADDUNDORECORD
                        | FOFX_EARLYFAILURE,
                )?;
                let sink: IFileOperationProgressSink = OnlyRecycle.into();
                let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
                operation.DeleteItem(&item, &sink)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deletion_for_good_is_refused() {
        let sink: IFileOperationProgressSink = OnlyRecycle.into();
        // SAFETY: the sink is live and looks at no item.
        unsafe {
            assert!(sink.PreDeleteItem(0, None).is_err());
            let recycle = TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32;
            assert!(sink.PreDeleteItem(recycle, None).is_ok());
        }
    }
}
