//! 原生「选择文件夹」对话框。
//!
//! 用 Windows Shell 的 `SHBrowseForFolderW`（不引额外 GUI 依赖），供界面「新建工程 →
//! 选择工作区」调用：`POST /api/dialog/folder` → `{ "path": "D:\\…" }` 或 `{ "cancelled": true }`。
//! 非 Windows 平台返回 `None`，由界面退回手动输入路径。

/// 弹出文件夹选择框，返回绝对路径；用户取消或平台不支持时返回 `None`。
#[cfg(windows)]
pub fn pick_folder(title: &str) -> Option<String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
    use windows_sys::Win32::UI::Shell::{
        SHBrowseForFolderW, SHGetPathFromIDListW, BFFM_INITIALIZED, BROWSEINFOW, BIF_EDITBOX, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GetForegroundWindow, GetSystemMetrics, GetWindowRect, IsWindow, SetWindowPos, SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOZORDER,
    };

    /// 默认的文件夹对话框又高又窄（约 600×615）；初始化后压到 580×420 并居中。
    /// Shell 在 BFFM_INITIALIZED 之后还会再布局一次，所以延时 150ms 再设一次尺寸；
    /// 同时把底部「文件夹(F):」输入框的宽度收窄（默认铺满整行，右边留一大片空白）。
    unsafe extern "system" fn resize_browse(hwnd: windows_sys::Win32::Foundation::HWND, umsg: u32, _lparam: isize, _data: isize) -> i32 {
        if umsg == BFFM_INITIALIZED {
            let raw = hwnd as isize;
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(180));
                let hwnd = raw as windows_sys::Win32::Foundation::HWND;
                unsafe {
                    if IsWindow(hwnd) == 0 {
                        return;
                    }
                    let (w, h) = (580i32, 420i32);
                    let sw = GetSystemMetrics(SM_CXSCREEN);
                    let sh = GetSystemMetrics(SM_CYSCREEN);
                    SetWindowPos(hwnd, std::ptr::null_mut(), ((sw - w) / 2).max(0), ((sh - h) / 2).max(0), w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                    let edit_cls: Vec<u16> = "Edit\0".encode_utf16().collect();
                    let edit = FindWindowExW(hwnd, std::ptr::null_mut(), edit_cls.as_ptr(), std::ptr::null());
                    if !edit.is_null() {
                        let mut r: windows_sys::Win32::Foundation::RECT = std::mem::zeroed();
                        if GetWindowRect(edit, &mut r) != 0 {
                            let eh = (r.bottom - r.top).max(1);
                            SetWindowPos(edit, std::ptr::null_mut(), 0, 0, 260, eh, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
                        }
                    }
                }
            });
        }
        0
    }

    unsafe {
        // 选择框跑在独立的阻塞线程里（spawn_blocking），这里按 STA 初始化 COM
        let _ = CoInitializeEx(std::ptr::null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
        let mut title_w: Vec<u16> = OsStr::new(title).encode_wide().chain(std::iter::once(0)).collect();
        let mut display = [0u16; 260];
        let mut bi: BROWSEINFOW = std::mem::zeroed();
        // 以当前前台窗口（刚点击「选择文件夹…」的应用窗口）为父窗口，避免对话框跑到浏览器后面
        bi.hwndOwner = GetForegroundWindow();
        bi.pszDisplayName = display.as_mut_ptr();
        bi.lpszTitle = title_w.as_mut_ptr();
        bi.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_EDITBOX;
        bi.lpfn = Some(resize_browse);
        let pidl = SHBrowseForFolderW(&bi);
        let mut out: Option<String> = None;
        if !pidl.is_null() {
            let mut buf = [0u16; 1024];
            if SHGetPathFromIDListW(pidl, buf.as_mut_ptr()) != 0 {
                let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
                out = Some(String::from_utf16_lossy(&buf[..len]));
            }
            CoTaskMemFree(pidl as *const core::ffi::c_void);
        }
        CoUninitialize();
        out.filter(|s| !s.trim().is_empty())
    }
}

#[cfg(not(windows))]
pub fn pick_folder(_title: &str) -> Option<String> {
    None
}
