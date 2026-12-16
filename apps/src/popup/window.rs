//! Win32 popup window, message loop, broker relay bridge, and adaptive coalesce timer.
use super::state::Popup;
use crate::{broker::Display, perf};
use std::{
    cell::RefCell,
    collections::VecDeque,
    ffi::c_void,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::{ScreenToClient, ValidateRect},
        System::{LibraryLoader::GetModuleHandleW, Registry::*, Threading::*},
        UI::{
            Controls::WM_MOUSELEAVE,
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent},
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, w},
};

const WM_APP_DISPLAY: u32 = WM_APP + 1;

struct OwnedHandle(HANDLE);
impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

pub fn read_system_dark() -> bool {
    let mut val = 1u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let err = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(std::ptr::from_mut(&mut val).cast()),
            Some(&mut size),
        )
    };
    err == ERROR_SUCCESS && val == 0
}

fn lparam_xy(lp: LPARAM) -> (i32, i32) {
    let raw = lp.0 as usize;
    ((raw & 0xffff) as i16 as i32, ((raw >> 16) & 0xffff) as i16 as i32)
}

unsafe fn popup_ptr(hwnd: HWND) -> Option<&'static RefCell<Popup>> {
    let p = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const RefCell<Popup>;
    if p.is_null() { None } else { Some(unsafe { &*p }) }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            unsafe {
                let _ = ValidateRect(Some(hwnd), None);
            }
            return LRESULT(0);
        }
        WM_APP_DISPLAY => return LRESULT(0),
        WM_NCHITTEST => {
            if let Some(cell) = unsafe { popup_ptr(hwnd) }
                && let Ok(p) = cell.try_borrow()
            {
                let (sx, sy) = lparam_xy(lp);
                let mut pt = POINT { x: sx, y: sy };
                if unsafe { ScreenToClient(hwnd, &mut pt).as_bool() } {
                    let s = p.scale().max(0.25);
                    if p.inside_card(pt.x as f32 / s, pt.y as f32 / s) {
                        return LRESULT(HTCLIENT as isize);
                    }
                }
            }
            return LRESULT(HTTRANSPARENT as isize);
        }
        WM_SETCURSOR => {
            if (lp.0 & 0xffff) as u32 == HTCLIENT
                && let Some(cell) = unsafe { popup_ptr(hwnd) }
                && let Ok(p) = cell.try_borrow()
            {
                let mut pt = POINT::default();
                let hand = if unsafe { GetCursorPos(&mut pt).is_ok() && ScreenToClient(hwnd, &mut pt).as_bool() } {
                    let s = p.scale().max(0.25);
                    p.hit(pt.x as f32 / s, pt.y as f32 / s).is_some()
                } else {
                    false
                };
                if let Ok(cur) = unsafe { LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }) } {
                    unsafe { SetCursor(Some(cur)); }
                }
                return LRESULT(1);
            }
        }
        WM_MOUSEMOVE => {
            if let Some(cell) = unsafe { popup_ptr(hwnd) }
                && let Ok(mut p) = cell.try_borrow_mut()
            {
                if !p.tracking {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    if unsafe { TrackMouseEvent(&mut tme).is_ok() } {
                        p.tracking = true;
                    }
                }
                let (cx, cy) = lparam_xy(lp);
                let s = p.scale().max(0.25);
                let hit = p.hit(cx as f32 / s, cy as f32 / s);
                p.set_hover(hit);
                return LRESULT(0);
            }
        }
        WM_MOUSELEAVE => {
            if let Some(cell) = unsafe { popup_ptr(hwnd) }
                && let Ok(mut p) = cell.try_borrow_mut()
            {
                p.tracking = false;
                p.set_hover(None);
                return LRESULT(0);
            }
        }
        WM_LBUTTONDOWN => {
            if let Some(cell) = unsafe { popup_ptr(hwnd) }
                && let Ok(p) = cell.try_borrow()
            {
                let (cx, cy) = lparam_xy(lp);
                let s = p.scale().max(0.25);
                if let Some(t) = p.hit(cx as f32 / s, cy as f32 / s) {
                    p.click(t);
                }
                return LRESULT(0);
            }
        }
        WM_MOUSEWHEEL => {
            if let Some(cell) = unsafe { popup_ptr(hwnd) }
                && let Ok(p) = cell.try_borrow()
                && p.visible
                && p.is_emoji()
            {
                let delta = ((wp.0 >> 16) & 0xffff) as i16;
                if delta != 0 {
                    p.wheel(delta > 0);
                }
                return LRESULT(0);
            }
        }
        WM_SETTINGCHANGE => {
            if let Some(cell) = unsafe { popup_ptr(hwnd) }
                && let Ok(mut p) = cell.try_borrow_mut()
            {
                p.set_system_dark(read_system_dark());
            }
        }
        WM_DPICHANGED => {
            if let Some(cell) = unsafe { popup_ptr(hwnd) }
                && let Ok(mut p) = cell.try_borrow_mut()
            {
                p.on_dpi_changed((wp.0 & 0xffff) as u32);
            }
            return LRESULT(0);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

fn create_popup_window() -> windows::core::Result<HWND> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let hinst: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("SuyanNativePopup");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst,
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED,
            class,
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(hinst),
            None,
        )
    }
}

fn arm_timer(timer: HANDLE, delay: Duration) -> bool {
    let due = -((delay.as_nanos() / 100).max(1) as i64);
    unsafe { SetWaitableTimer(timer, &due, 0, None, None, false).is_ok() }
}

fn drain_queue(
    queue: &Mutex<VecDeque<Display>>,
    notified: &AtomicBool,
    pending_show: &mut Option<Display>,
) -> Option<Display> {
    notified.store(false, Ordering::SeqCst);
    let mut latest = None;
    let mut q = queue.lock().unwrap();
    while let Some(d) = q.pop_front() {
        let is_quit = matches!(d, Display::Quit);
        latest = Some(d);
        if is_quit {
            q.clear();
            return latest;
        }
    }
    drop(q);
    match latest {
        Some(Display::Show(..)) => {
            *pending_show = latest;
            None
        }
        Some(other) => {
            *pending_show = None;
            Some(other)
        }
        None => None,
    }
}

/// Runs the native Win32 popup event loop until `Display::Quit` or `WM_QUIT`.
pub fn run(rx: async_channel::Receiver<Display>) -> windows::core::Result<()> {
    let hwnd = create_popup_window()?;
    let popup_box = Box::new(RefCell::new(Popup::new(hwnd, read_system_dark())));
    let raw_popup = Box::into_raw(popup_box);
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw_popup as isize);
    }

    let timer = unsafe {
        CreateWaitableTimerExW(
            None,
            None,
            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
            TIMER_ALL_ACCESS.0,
        )
    }
    .map(OwnedHandle)
    .ok();

    let queue = Arc::new(Mutex::new(VecDeque::<Display>::new()));
    let notified = Arc::new(AtomicBool::new(false));
    let relay_q = queue.clone();
    let relay_n = notified.clone();
    let hwnd_raw = hwnd.0 as usize;
    let rx_close = rx.clone();
    let relay = std::thread::spawn(move || {
        let hwnd = HWND(hwnd_raw as *mut c_void);
        while let Ok(msg) = rx.recv_blocking() {
            {
                let mut q = relay_q.lock().unwrap();
                q.push_back(msg);
            }
            if !relay_n.swap(true, Ordering::SeqCst) {
                unsafe {
                    let _ = PostMessageW(Some(hwnd), WM_APP_DISPLAY, WPARAM(0), LPARAM(0));
                }
            }
        }
    });

    let mut pending_show: Option<Display> = None;
    let mut timer_armed = false;
    let mut msg = MSG::default();

    'outer: loop {
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() } {
            if msg.message == WM_QUIT {
                break 'outer;
            }
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        if let Some(immediate) = drain_queue(&queue, &notified, &mut pending_show) {
            if matches!(immediate, Display::Quit) {
                perf::flush();
                break 'outer;
            }
            if timer_armed {
                if let Some(t) = &timer {
                    unsafe {
                        let _ = CancelWaitableTimer(t.0);
                    }
                }
                timer_armed = false;
            }
            let _ = unsafe { &*raw_popup }.borrow_mut().apply(immediate);
            continue;
        }

        if pending_show.is_some() {
            let remaining = {
                let p = unsafe { &*raw_popup }.borrow();
                p.last_show
                    .map(|last| p.interval.saturating_sub(last.elapsed()))
                    .unwrap_or(Duration::ZERO)
            };
            if remaining.is_zero() || timer.is_none() {
                if timer_armed {
                    if let Some(t) = &timer {
                        unsafe {
                            let _ = CancelWaitableTimer(t.0);
                        }
                    }
                    timer_armed = false;
                }
                if let Some(show) = pending_show.take() {
                    let _ = unsafe { &*raw_popup }.borrow_mut().apply(show);
                }
                continue;
            } else if !timer_armed && let Some(t) = &timer {
                timer_armed = arm_timer(t.0, remaining);
            }
        }

        let handles = timer
            .as_ref()
            .filter(|_| timer_armed)
            .map(|t| [t.0]);
        let wait = unsafe {
            MsgWaitForMultipleObjectsEx(
                handles.as_ref().map(|h| h.as_slice()),
                INFINITE,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            )
        };
        if wait == WAIT_OBJECT_0 && timer_armed {
            timer_armed = false;
        }
    }

    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = DestroyWindow(hwnd);
        drop(Box::from_raw(raw_popup));
    }
    rx_close.close();
    let _ = relay.join();
    Ok(())
}
