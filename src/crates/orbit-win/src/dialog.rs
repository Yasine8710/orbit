//! Native message boxes.
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, FOS_FORCEFILESYSTEM,
    FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND, MB_TOPMOST,
    MB_YESNO,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Lets the user choose a folder. None if they changed their mind. Blocks; call it from a worker thread.
pub fn pick_folder(title: &str, start: Option<&Path>) -> Option<PathBuf> {
    let title = wide(title);
    let start = start.map(|p| wide(&p.to_string_lossy()));
    // SAFETY: COM is started and ended on this thread, every buffer is NUL-terminated and outlives its call, and the returned
    // string is copied out before it is freed.
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let pick = || -> windows::core::Result<PathBuf> {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            d.SetOptions(d.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
            d.SetTitle(PCWSTR(title.as_ptr()))?;
            if let Some(s) = &start {
                let item: windows::core::Result<IShellItem> =
                    SHCreateItemFromParsingName(PCWSTR(s.as_ptr()), None);
                if let Ok(item) = item {
                    let _ = d.SetFolder(&item);
                }
            }
            d.Show(None)?;
            let name = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_string();
            CoTaskMemFree(Some(name.0 as *const _));
            Ok(PathBuf::from(path?))
        };
        let path = pick().ok();
        if com.is_ok() {
            CoUninitialize();
        }
        path
    }
}

/// An information box with one OK button. Blocks until it is closed, so call it from a worker thread.
pub fn info(title: &str, message: &str, detail: &str) {
    let text = format!("{message}\n\n{detail}");
    let (t, m) = (wide(title), wide(&text));
    // SAFETY: both buffers are NUL-terminated and outlive the call.
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(m.as_ptr()),
            PCWSTR(t.as_ptr()),
            MB_OK | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND,
        );
    }
}

/// A Yes/No question with No as the default, so a stray Enter cannot answer it. Blocks; call it from a worker thread.
pub fn ask_yes_no(title: &str, message: &str, detail: &str) -> bool {
    let text = format!("{message}\n\n{detail}");
    let (t, m) = (wide(title), wide(&text));
    // SAFETY: both buffers are NUL-terminated and outlive the call.
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(m.as_ptr()),
            PCWSTR(t.as_ptr()),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND,
        ) == IDYES
    }
}
