//! The install-folder picker. GPUI's picker cannot specify a starting directory.
//! Called on GPUI's COM-initialized foreground thread, just like its native picker.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use windows::core::{HSTRING, HRESULT};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName,
    FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};

pub fn pick(initial: &Path, owner: usize) -> windows::core::Result<Option<PathBuf>> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR)?;
        // SetFolder overrides Windows' last-used Documents location. A disappearing or
        // inaccessible starting folder must not prevent the picker from opening.
        for dir in [initial, Path::new(r"C:\")] {
            let folder: windows::core::Result<IShellItem> = SHCreateItemFromParsingName(&HSTRING::from(dir.as_os_str()), None);
            if let Ok(folder) = folder {
                if dialog.SetFolder(&folder).is_ok() { break; }
            }
        }
        match dialog.Show((owner != 0).then_some(HWND(owner as *mut _))) {
            Ok(()) => {}
            Err(e) if e.code() == HRESULT::from_win32(1223) => return Ok(None),
            Err(e) => return Err(e),
        }
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = PathBuf::from(OsString::from_wide(name.as_wide()));
        CoTaskMemFree(Some(name.0.cast()));
        Ok(Some(path))
    }
}
