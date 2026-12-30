use std::path::PathBuf;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_APP;
pub(crate) const PICK_FOLDER: u32 = WM_APP + 10;
pub(crate) const PICK_BOOKMARKS: u32 = WM_APP + 11;
pub(crate) const PICK_BACKUP: u32 = WM_APP + 12;
pub(crate) const PICK_RESTORE: u32 = WM_APP + 13;
pub(crate) const PICK_HISTORY: u32 = WM_APP + 14;
pub(crate) const PICK_PASSWORDS: u32 = WM_APP + 15;
pub(crate) const PICK_BROWSER_PROFILE: u32 = WM_APP + 16;

pub(crate) unsafe fn pick_directory(owner: HWND, purpose: u32) -> windows::core::Result<PathBuf> {
    use windows::core::w;
    use windows::Win32::{Foundation::HWND as Window, System::Com::*, UI::Shell::*};
    CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    let result = (|| {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(
            dialog.GetOptions()?
                | FOS_PICKFOLDERS
                | FOS_FORCEFILESYSTEM
                | FOS_DONTADDTORECENT
                | FOS_PATHMUSTEXIST,
        )?;
        dialog.SetTitle(match purpose {
            PICK_BACKUP => w!("Куда сохранить копию профиля Cirrio"),
            PICK_RESTORE => w!("Выбери папку Cirrio-profile-backup"),
            PICK_BROWSER_PROFILE => w!("Выбери папку профиля другого браузера"),
            _ => w!("Папка загрузок Cirrio"),
        })?;
        dialog.Show(Some(Window(owner)))?;
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let text = path.to_string();
        CoTaskMemFree(Some(path.0.cast()));
        Ok(PathBuf::from(text?))
    })();
    CoUninitialize();
    result
}

pub(crate) unsafe fn pick_file(owner: HWND, purpose: u32) -> windows::core::Result<PathBuf> {
    use windows::core::w;
    use windows::Win32::{Foundation::HWND as Window, System::Com::*, UI::Shell::*};
    CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    let result = (|| {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(
            dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_DONTADDTORECENT,
        )?;
        dialog.SetTitle(match purpose {
            PICK_HISTORY => w!("История браузера · JSON"),
            PICK_PASSWORDS => w!("CSV паролей браузера"),
            _ => w!("Закладки браузера · HTML или JSON"),
        })?;
        dialog.Show(Some(Window(owner)))?;
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let text = path.to_string();
        CoTaskMemFree(Some(path.0.cast()));
        Ok(PathBuf::from(text?))
    })();
    CoUninitialize();
    result
}
