use std::{
    ffi::c_void,
    mem::size_of,
    os::windows::process::CommandExt,
    path::Path,
    process::{Child, Command},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, GlobalFree, HANDLE, HWND, LPARAM, WPARAM},
        Graphics::{
            Dwm::{
                DWM_WINDOW_CORNER_PREFERENCE, DWMWA_USE_IMMERSIVE_DARK_MODE,
                DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND,
                DwmSetWindowAttribute,
            },
            Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow},
        },
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
                JobObjectExtendedLimitInformation, SetInformationJobObject,
            },
            LibraryLoader::GetModuleHandleW,
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
            Threading::{CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW, GetCurrentProcess},
        },
        UI::{
            Shell::ShellExecuteW,
            WindowsAndMessaging::{
                IsZoomed, LoadIconW, MB_ICONERROR, MB_OK, MessageBoxW, SW_SHOWNORMAL,
                SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetWindowPos, WM_SETICON,
            },
        },
    },
    core::{BOOL, HSTRING, PCWSTR, w},
};

const CF_UNICODETEXT: u32 = 13;

/// Assigns the current process to a Win32 Job Object configured with
/// `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK`.
///
/// The returned handle MUST remain open for the lifetime of the process (leaked on exit)
/// so that when `suyan-settings.exe` exits, the OS immediately terminates all WebView2
/// (`msedgewebview2.exe`) child processes in the job with zero residual processes.
/// External tools intended to outlive the settings window (e.g. updater, explorer, server)
/// break away via `CREATE_BREAKAWAY_FROM_JOB`.
pub fn attach_kill_on_close_job() -> Option<isize> {
    unsafe {
        let job = CreateJobObjectW(None, None).ok()?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
        if SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
        .is_err()
        {
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
            .is_err()
            {
                let _ = CloseHandle(job);
                return None;
            }
        }
        if AssignProcessToJobObject(job, GetCurrentProcess()).is_err() {
            let _ = CloseHandle(job);
            return None;
        }
        Some(job.0 as isize)
    }
}

/// Spawns a child process detached from our kill-on-close Job Object so it survives
/// after `suyan-settings.exe` exits. Falls back to normal spawn if an outer parent job
/// forbids breakaway.
pub fn spawn_detached(mut make_cmd: impl FnMut() -> Command, no_window: bool) -> std::io::Result<Child> {
    let base_flags = if no_window { CREATE_NO_WINDOW.0 } else { 0 };
    let mut cmd = make_cmd();
    cmd.creation_flags(base_flags | CREATE_BREAKAWAY_FROM_JOB.0);
    match cmd.spawn() {
        Ok(child) => Ok(child),
        Err(_) => {
            let mut fallback = make_cmd();
            if base_flags != 0 {
                fallback.creation_flags(base_flags);
            }
            fallback.spawn()
        }
    }
}

pub fn hwnd_from_isize(raw: isize) -> HWND {
    HWND(raw as *mut c_void)
}

pub fn set_window_icon(raw_hwnd: isize) {
    let hwnd = hwnd_from_isize(raw_hwnd);
    unsafe {
        if let Ok(module) = GetModuleHandleW(None)
            && let Ok(icon) = LoadIconW(Some(module.into()), PCWSTR(1 as _))
        {
            for size in [0usize, 1usize] {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(size)),
                    Some(LPARAM(icon.0 as isize)),
                );
            }
        }
    }
}

pub fn is_window_maximized(raw_hwnd: isize) -> bool {
    let hwnd = hwnd_from_isize(raw_hwnd);
    unsafe { IsZoomed(hwnd).as_bool() }
}

pub fn set_window_corners(raw_hwnd: isize, rounded: bool) {
    let hwnd = hwnd_from_isize(raw_hwnd);
    let corner = if rounded {
        DWMWCP_ROUND
    } else {
        DWMWCP_DONOTROUND
    };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
    }
}

pub fn apply_dwm_style(raw_hwnd: isize, dark: bool) {
    let hwnd = hwnd_from_isize(raw_hwnd);
    set_window_corners(raw_hwnd, !is_window_maximized(raw_hwnd));
    unsafe {
        let use_dark = BOOL::from(dark);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&use_dark as *const BOOL).cast(),
            size_of::<BOOL>() as u32,
        );
    }
}

pub fn center_window_on_work_area(raw_hwnd: isize, width: i32, height: i32) {
    let hwnd = hwnd_from_isize(raw_hwnd);
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let work = info.rcWork;
            let work_w = work.right - work.left;
            let work_h = work.bottom - work.top;
            let x = work.left + ((work_w - width) / 2).max(0);
            let y = work.top + ((work_h - height) / 2).max(0);
            let _ = SetWindowPos(
                hwnd,
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

pub fn is_system_dark() -> bool {
    unsafe {
        let mut value: u32 = 1;
        let mut size = size_of::<u32>() as u32;
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        );
        if status.is_ok() {
            return value == 0;
        }
    }
    false
}

pub fn copy_text_to_clipboard(text: &str) -> anyhow::Result<()> {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = wide.len() * size_of::<u16>();
    unsafe {
        OpenClipboard(None).map_err(|e| anyhow::anyhow!("打开剪贴板失败：{e}"))?;
        struct ClipboardGuard;
        impl Drop for ClipboardGuard {
            fn drop(&mut self) {
                unsafe {
                    let _ = CloseClipboard();
                }
            }
        }
        let _guard = ClipboardGuard;

        EmptyClipboard().map_err(|e| anyhow::anyhow!("清空剪贴板失败：{e}"))?;
        let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len)
            .map_err(|e| anyhow::anyhow!("分配剪贴板内存失败：{e}"))?;
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            let _ = GlobalFree(Some(hmem));
            anyhow::bail!("锁定剪贴板内存失败");
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr.cast::<u16>(), wide.len());
        let _ = GlobalUnlock(hmem);

        if SetClipboardData(CF_UNICODETEXT, Some(HANDLE(hmem.0))).is_err() {
            let _ = GlobalFree(Some(hmem));
            anyhow::bail!("写入剪贴板失败");
        }
    }
    Ok(())
}

pub fn open_file_external(path: &Path) -> anyhow::Result<()> {
    let hpath = HSTRING::from(path.as_os_str());
    let ret = unsafe { ShellExecuteW(None, w!("open"), &hpath, None, None, SW_SHOWNORMAL) };
    if (ret.0 as usize) > 32 {
        return Ok(());
    }
    // Many Windows installations have no default program registered for `.tsv`.
    spawn_detached(
        || {
            let mut cmd = Command::new("notepad.exe");
            cmd.arg(path);
            cmd
        },
        false,
    )
    .map_err(|e| anyhow::anyhow!("无法打开短语文件：{e}"))?;
    Ok(())
}

pub fn show_error_dialog(title: &str, message: &str) {
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(message),
            &HSTRING::from(title),
            MB_OK | MB_ICONERROR,
        );
    }
}
