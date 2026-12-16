#[cfg(any(feature = "gpui-popup", feature = "playground"))]
use raw_window_handle::{HasWindowHandle,RawWindowHandle};
use suyan_core::*;
use std::{cell::Cell, time::Duration};
use windows::Win32::{
    Foundation::*,
    UI::{WindowsAndMessaging::*,Shell::{SetWindowSubclass,DefSubclassProc},HiDpi::*},
    Graphics::{Gdi::*,Dwm::*},
    System::Threading::*,
};
#[cfg(any(feature = "gpui-popup", feature = "playground"))]
pub fn handle(window:&gpui::Window)->HWND{
    match HasWindowHandle::window_handle(window).unwrap().as_raw(){
        RawWindowHandle::Win32(h)=>HWND(h.hwnd.get() as _),_=>unreachable!()
    }
}
unsafe extern "system" fn mouse(h:HWND,m:u32,w:WPARAM,l:LPARAM,_:usize,_:usize)->LRESULT{
    if m==WM_MOUSEACTIVATE{return LRESULT(MA_NOACTIVATE as isize);}
    unsafe{DefSubclassProc(h,m,w,l)}
}
pub fn init(h:HWND){unsafe{
    let flags=GetWindowLongW(h,GWL_EXSTYLE) as u32|WS_EX_NOACTIVATE.0|WS_EX_TOOLWINDOW.0;
    SetWindowLongW(h,GWL_EXSTYLE,flags as _);
    SetWindowLongW(h,GWL_STYLE,WS_POPUP.0 as _);
    let _=SetWindowSubclass(h,Some(mouse),101,0);
    let _=DwmSetWindowAttribute(h,DWMWA_WINDOW_CORNER_PREFERENCE,(&DWMWCP_ROUND as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),4);
}}
pub fn hide(h:HWND){unsafe{let _=ShowWindow(h,SW_HIDE);SetWindowLongPtrW(h,GWLP_HWNDPARENT,0);}}
#[derive(Clone,Copy,PartialEq,Eq)]
pub struct PlacedRect {pub owner:i64,pub x:i32,pub y:i32,pub w:i32,pub h:i32}
#[derive(Clone,Copy,PartialEq)]
pub struct WorkArea {rect:RECT,scale:f32,hz:u32}
impl WorkArea {
    pub fn logical(self)->(f32,f32) {
        let r=self.rect;
        ((r.right-r.left) as f32/self.scale, (r.bottom-r.top) as f32/self.scale)
    }
    pub fn scale(self)->f32 {
        self.scale
    }
    pub fn min_update_interval(self)->Duration {
        if self.hz>=60 {
            Duration::from_micros((750_000 / self.hz.clamp(60, 240) as u64).clamp(2_800, 6_500))
        } else {
            // Headless or unrecognized refresh rate: keep 60-165 Hz unthrottled while coalescing >220 Hz bursts.
            Duration::from_micros(4_500)
        }
    }
}
pub fn work_area(a:Anchor)->Option<WorkArea>{unsafe{
    let monitor=MonitorFromPoint(POINT{x:a.left,y:a.top},MONITOR_DEFAULTTONEAREST);
    let mut info=MONITORINFOEXW{
        monitorInfo: MONITORINFO{cbSize:std::mem::size_of::<MONITORINFOEXW>() as _,..Default::default()},
        ..Default::default()
    };
    if !GetMonitorInfoW(monitor,std::ptr::from_mut(&mut info).cast()).as_bool(){return None;}
    let r=info.monitorInfo.rcWork;
    let mut dx=96;let mut dy=96;
    let _=GetDpiForMonitor(monitor,MDT_EFFECTIVE_DPI,&mut dx,&mut dy);
    let scale=dx.max(1) as f32/96.;
    let mut dm=DEVMODEW{dmSize:std::mem::size_of::<DEVMODEW>() as _,..Default::default()};
    let hz=if EnumDisplaySettingsW(windows::core::PCWSTR(info.szDevice.as_ptr()),ENUM_CURRENT_SETTINGS,&mut dm).as_bool() && dm.dmDisplayFrequency>1 {
        dm.dmDisplayFrequency
    } else { 0 };
    Some(WorkArea{rect:r,scale,hz})
}}
pub fn compute_rect(a:Anchor,area:WorkArea,width:f32,height:f32)->PlacedRect {
    let WorkArea{rect:r,scale,..}=area;
    let w=((width*scale).ceil() as i32).min(r.right-r.left).max(1);
    let t=((height*scale).ceil() as i32).min(r.bottom-r.top).max(1);
    let x=a.left.clamp(r.left,r.right-w);let gap=(4.*scale) as i32;
    let y=if a.bottom+gap+t<=r.bottom{a.bottom+gap}else{a.top-gap-t}.clamp(r.top,r.bottom-t);
    PlacedRect{owner:a.owner,x,y,w,h:t}
}
pub fn owner_active(owner:i64)->bool{unsafe{
    let owner=HWND(owner as _);
    owner.is_invalid()||(IsWindow(Some(owner)).as_bool()&&GetAncestor(owner,GA_ROOT)==GetAncestor(GetForegroundWindow(),GA_ROOT))
}}
pub fn place(h:HWND,prev:Option<PlacedRect>,next:PlacedRect)->bool{unsafe{
    if !owner_active(next.owner){
        hide(h);return false;
    }
    if prev.is_none_or(|p|p.owner!=next.owner) {
        SetWindowLongPtrW(h,GWLP_HWNDPARENT,next.owner as isize);
    }
    let mut flags=SWP_NOACTIVATE|SWP_NOOWNERZORDER;
    let insert_after=if let Some(p)=prev {
        flags|=SWP_NOZORDER;
        if p.x==next.x && p.y==next.y { flags|=SWP_NOMOVE; }
        if p.w==next.w && p.h==next.h { flags|=SWP_NOSIZE; }
        None
    } else {
        flags|=SWP_SHOWWINDOW;
        Some(HWND_TOPMOST)
    };
    let _=SetWindowPos(h,insert_after,next.x,next.y,next.w,next.h,flags);
    true
}}
pub fn sleep_precise(delay: Duration) {
    if delay.is_zero() { return; }
    thread_local! {
        static TIMER: Cell<isize> = const { Cell::new(0) };
    }
    unsafe {
        let mut raw = TIMER.with(Cell::get);
        if raw == 0 {
            if let Ok(h) = CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0) {
                raw = h.0 as isize;
                TIMER.with(|c| c.set(raw));
            } else {
                raw = -1;
                TIMER.with(|c| c.set(-1));
            }
        }
        if raw > 0 {
            let h = HANDLE(raw as *mut _);
            let due = -((delay.as_nanos() / 100).max(1) as i64);
            if SetWaitableTimer(h, &due, 0, None, None, false).is_ok() {
                let _ = WaitForSingleObject(h, INFINITE);
                return;
            }
        }
    }
    std::thread::sleep(delay);
}
pub fn choose(a:Anchor,i:usize,serial:u32){unsafe{
    let _=PostMessageW(Some(HWND(a.sink as _)),CLICK,WPARAM(i),LPARAM(serial as isize));
}}
pub fn pick_emoji(a:Anchor,id:u16,serial:u32){unsafe{
    let _=PostMessageW(Some(HWND(a.sink as _)),PICK_EMOJI,WPARAM(id as usize),LPARAM(serial as isize));
}}
pub fn emoji_cmd(a:Anchor,cmd:u16,serial:u32){unsafe{
    let _=PostMessageW(Some(HWND(a.sink as _)),EMOJI_CMD,WPARAM(cmd as usize),LPARAM(serial as isize));
}}
