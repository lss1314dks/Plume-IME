use raw_window_handle::{HasWindowHandle,RawWindowHandle};
use suyan_core::*;
use windows::Win32::{Foundation::*,UI::{WindowsAndMessaging::*,Shell::{SetWindowSubclass,DefSubclassProc},HiDpi::*},Graphics::{Gdi::*,Dwm::*}};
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
#[derive(Clone,Copy,PartialEq)]
pub struct WorkArea {rect:RECT,scale:f32}
impl WorkArea {
    pub fn logical(self)->(f32,f32) {
        let r=self.rect;
        ((r.right-r.left) as f32/self.scale, (r.bottom-r.top) as f32/self.scale)
    }
}
pub fn work_area(a:Anchor)->Option<WorkArea>{unsafe{
    let monitor=MonitorFromPoint(POINT{x:a.left,y:a.top},MONITOR_DEFAULTTONEAREST);
    let mut info=MONITORINFO{cbSize:std::mem::size_of::<MONITORINFO>() as _,..Default::default()};
    if !GetMonitorInfoW(monitor,&mut info).as_bool(){return None;}
    let r=info.rcWork;
    let mut dx=96;let mut dy=96;
    let _=GetDpiForMonitor(monitor,MDT_EFFECTIVE_DPI,&mut dx,&mut dy);
    let scale=dx.max(1) as f32/96.;
    Some(WorkArea{rect:r,scale})
}}
pub fn place(h:HWND,a:Anchor,area:WorkArea,width:f32,height:f32)->bool{unsafe{
    let owner=HWND(a.owner as _);
    if !owner.is_invalid() && (!IsWindow(Some(owner)).as_bool()||GetAncestor(owner,GA_ROOT)!=GetAncestor(GetForegroundWindow(),GA_ROOT)){
        hide(h);return false;
    }
    let WorkArea{rect:r,scale}=area;
    let w=((width*scale).ceil() as i32).min(r.right-r.left);
    let t=((height*scale).ceil() as i32).min(r.bottom-r.top);
    let x=a.left.clamp(r.left,r.right-w);let gap=(4.*scale) as i32;
    let y=if a.bottom+gap+t<=r.bottom{a.bottom+gap}else{a.top-gap-t}.clamp(r.top,r.bottom-t);
    SetWindowLongPtrW(h,GWLP_HWNDPARENT,a.owner as isize);
    let _=SetWindowPos(h,Some(HWND_TOPMOST),x,y,w,t,SWP_NOACTIVATE|SWP_SHOWWINDOW|SWP_NOOWNERZORDER);
    true
}}
pub fn choose(a:Anchor,i:usize,serial:u32){unsafe{
    let _=PostMessageW(Some(HWND(a.sink as _)),CLICK,WPARAM(i),LPARAM(serial as isize));
}}
pub fn pick_emoji(a:Anchor,id:u16,serial:u32){unsafe{
    let _=PostMessageW(Some(HWND(a.sink as _)),PICK_EMOJI,WPARAM(id as usize),LPARAM(serial as isize));
}}
pub fn emoji_cmd(a:Anchor,cmd:u16,serial:u32){unsafe{
    let _=PostMessageW(Some(HWND(a.sink as _)),EMOJI_CMD,WPARAM(cmd as usize),LPARAM(serial as isize));
}}
