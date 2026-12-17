#![allow(non_snake_case,unsafe_op_in_unsafe_fn)]
use std::{cell::{Cell,RefCell},rc::{Rc,Weak},ffi::c_void,mem::ManuallyDrop,path::PathBuf};
use windows::{core::*,Win32::{Foundation::*,System::{Com::*,LibraryLoader::*,Registry::*,Threading::*},UI::{TextServices::*,Input::KeyboardAndMouse::*,WindowsAndMessaging::*}}};
use suyan_core::*;
mod edit;
mod register;
mod ui;
use register::*;

#[implement(ITfTextInputProcessorEx,ITfKeyEventSink,ITfThreadMgrEventSink)]
struct Service { state:Rc<State> }

#[derive(Default)]
struct State {
    tid:Cell<u32>,manager:RefCell<Option<ITfThreadMgr>>,cookie:Cell<Option<u32>>,
    session:Cell<u64>, serial:Cell<u32>, connected:Cell<bool>,had_session:Cell<bool>,secure:Cell<bool>,
    context:RefCell<Option<ITfContext>>,composition:RefCell<Option<ITfComposition>>,
    tap:RefCell<ShiftTap>,current:RefCell<Frame>,sink:Cell<HWND>,
    ui:Cell<Option<u32>>, visible:Cell<bool>, layout:Cell<Option<u32>>,last:Cell<Option<Anchor>>,
    button:RefCell<Option<ITfLangBarItem>>,button_sink:RefCell<Option<ITfLangBarItemSink>>,
    flags:Cell<u32>,retry:Cell<u64>,busy:Cell<bool>,last_digit:Cell<bool>,within_app:Cell<bool>
}
impl State{
    fn ask(&self,action:Action)->Option<Frame>{
        let serial=self.serial.get().wrapping_add(1);self.serial.set(serial);
        let out=ipc::call(&Request{session:self.session.get(),serial,action});
        if out.is_none(){self.connected.set(false);}
        out
    }
    fn set_frame(&self, frame: Frame) {
        let english = frame.english;
        let old = self.current.replace(frame);
        if old.english != english {
            // A language bar may synchronously call GetIcon during OnUpdate.
            let sink = self.button_sink.borrow().clone();
            if let Some(sink) = sink {
                unsafe { let _ = sink.OnUpdate(TF_LBI_ICON | TF_LBI_TEXT); }
            }
        }
    }
    fn focus(&self)->bool{
        if self.connected.get(){return true}
        if self.secure.get(){return false}
        let exe=std::env::current_exe().unwrap_or_default().to_string_lossy().to_lowercase();
        let action=if self.within_app.replace(false){Action::FocusControl(exe)}else{Action::Focus(exe)};
        if let Some(f)=self.ask(action){
            self.connected.set(true);self.had_session.set(true);self.set_frame(f);return true
        }
        unsafe{
            let now=windows::Win32::System::SystemInformation::GetTickCount64();
            if now>=self.retry.get(){
                self.retry.set(now+3000);
                launch("suyan-server.exe");
            }
        }
        false
    }
    fn end_ui(&self) {
        if let Some(id)=self.ui.take() && let Some(m)=self.manager.borrow().as_ref()
            && let Ok(um)=m.cast::<ITfUIElementMgr>(){unsafe{let _=um.EndUIElement(id);}}
        self.last.set(None);
    }
    fn reset(self:&Rc<Self>){self.reset_with(false);}
    fn reset_with(self:&Rc<Self>,within_app:bool){
        self.tap.replace(ShiftTap::default());
        self.end_ui();
        if self.had_session.replace(false){
            self.ask(if within_app{Action::BlurControl}else{Action::Blur});
        }
        self.within_app.set(within_app);
        self.connected.set(false);
        self.last_digit.set(false);
        let english = self.current.borrow().english;
        self.current.replace(Frame { english, ..Frame::default() });
        let ctx=self.context.take();
        if let Some(c)=ctx.as_ref() && let Some(cookie)=self.layout.take() && let Ok(src)=c.cast::<ITfSource>(){
            unsafe{let _=src.UnadviseSink(cookie);}
        }
        if let (Some(c),Some(comp))=(ctx,self.composition.take()){
            let session:ITfEditSession=edit::Finish(comp).into();
            unsafe{let _=c.RequestEditSession(self.tid.get(),&session,TF_ES_READWRITE);}
        }
        self.session.set((self.session.get()&0xffff_ffff_0000_0000)|self.session.get().wrapping_add(1)&0xffff_ffff);
    }
    fn bind(self:&Rc<Self>,c:&ITfContext){
        if self.context.borrow().as_ref()==Some(c){return}
        if self.context.borrow().is_some(){self.reset_with(true);}
        self.context.replace(Some(c.clone()));
        if let Ok(source)=c.cast::<ITfSource>(){
            let sink:ITfTextLayoutSink=edit::Layout(Rc::downgrade(self)).into();
            self.layout.set(unsafe{source.AdviseSink(&ITfTextLayoutSink::IID,&sink)}.ok());
        }
    }
    fn key(self:&Rc<Self>,c:&ITfContext,key:Key)->bool{
        if self.busy.replace(true){return false}
        let result=self.do_key(c,key);
        self.busy.set(false);
        if result.is_err(){self.reset()}
        result.unwrap_or(false)
    }
    fn do_key(self:&Rc<Self>,c:&ITfContext,key:Key)->Result<bool>{
        self.bind(c);
        if !self.focus(){return Ok(false)}
        let request:ITfEditSession=edit::Edit{state:self.clone(),ctx:c.clone(),generation:self.session.get(),key:Some(key)}.into();
        let hr=unsafe{c.RequestEditSession(self.tid.get(),&request,TF_ES_SYNC|TF_ES_READWRITE)}?;
        if hr==TF_E_SYNCHRONOUS {
            unsafe{c.RequestEditSession(self.tid.get(),&request,TF_ES_ASYNC|TF_ES_READWRITE)}?.ok()?;
            return Ok(true)
        }
        hr.ok()?;
        Ok(hr!=S_FALSE && self.current.borrow().eaten)
    }
}

impl ITfTextInputProcessor_Impl for Service_Impl{
    fn Activate(&self,m:Ref<ITfThreadMgr>,id:u32)->Result<()>{self.ActivateEx(m,id,0)}
    fn Deactivate(&self)->Result<()>{
        let s=&self.state;
        s.reset();
        if let Some(m)=s.manager.take(){unsafe{
            if let Ok(k)=m.cast::<ITfKeystrokeMgr>(){let _=k.UnadviseKeyEventSink(s.tid.get());}
            if let Some(cookie)=s.cookie.take() && let Ok(source)=m.cast::<ITfSource>(){let _=source.UnadviseSink(cookie);}
            if let Some(item)=s.button.take() && let Ok(items)=m.cast::<ITfLangBarItemMgr>(){let _=items.RemoveItem(&item);}
        }}
        let hwnd=s.sink.take();if !hwnd.is_invalid(){unsafe{let _=DestroyWindow(hwnd);}}
        s.button_sink.take();Ok(())
    }
}
impl ITfTextInputProcessorEx_Impl for Service_Impl{
    fn ActivateEx(&self,m:Ref<ITfThreadMgr>,id:u32,flags:u32)->Result<()>{
        let m=m.ok()?;let s=&self.state;
        s.tid.set(id);s.flags.set(flags);s.secure.set(flags&TF_TMF_SECUREMODE!=0);
        if s.secure.get(){return Ok(())}
        s.session.set(((std::process::id() as u64)<<32)|unsafe{GetCurrentThreadId() as u64}.wrapping_mul(65537)&0xffff_ffff);
        s.manager.replace(Some(m.clone()));
        unsafe{
            m.cast::<ITfKeystrokeMgr>()?.AdviseKeyEventSink(id,&self.to_interface::<ITfKeyEventSink>(),true)?;
            if let Ok(src)=m.cast::<ITfSource>(){
                s.cookie.set(src.AdviseSink(&ITfThreadMgrEventSink::IID,&self.to_interface::<ITfThreadMgrEventSink>()).ok());
            }
            ui::install(s,m);
        }
        Ok(())
    }
}
impl ITfThreadMgrEventSink_Impl for Service_Impl{
    fn OnInitDocumentMgr(&self,_:Ref<ITfDocumentMgr>)->Result<()>{Ok(())}
    fn OnUninitDocumentMgr(&self,_:Ref<ITfDocumentMgr>)->Result<()>{Ok(())}
    fn OnSetFocus(&self,m:Ref<ITfDocumentMgr>,old:Ref<ITfDocumentMgr>)->Result<()>{
        if m.as_ref()!=old.as_ref(){
            let within_app = m.as_ref().is_some() && old.as_ref().is_some();
            self.state.reset_with(within_app);
            if m.as_ref().is_some(){self.state.focus();}
        }
        Ok(())
    }
    fn OnPushContext(&self,_:Ref<ITfContext>)->Result<()>{Ok(())}
    fn OnPopContext(&self,c:Ref<ITfContext>)->Result<()>{if self.state.context.borrow().as_ref()==c.as_ref(){self.state.reset()} Ok(())}
}
fn pressed(v:VIRTUAL_KEY)->bool{unsafe{GetKeyState(v.0 as i32)<0}}
fn shift(v:usize)->bool{matches!(v,16|160|161)}
fn translate(s:&State,v:usize)->Option<Key>{
    let ctrl=pressed(VK_CONTROL);let sh=pressed(VK_SHIFT);
    if pressed(VK_MENU)||pressed(VK_LWIN)||pressed(VK_RWIN)||shift(v){return None}
    if s.current.borrow().english || unsafe{GetKeyState(20)}&1!=0{return None}
    if ctrl{return (v==190&&!sh).then_some(Key::Punctuation)}
    if sh&&v==32{return Some(Key::Width)}
    let active=!s.current.borrow().preedit.is_empty();
    if v==9 && (s.current.borrow().emoji || s.current.borrow().mixed_edit) {
        return Some(if sh { Key::PrevTab } else { Key::NextTab });
    }
    // Refuse idle numeric keys already in TestKeyDown. Some hosts never forward
    // a key to their editor once the IME says it intends to handle it.
    if !active && (matches!(v,96..=111) || (!sh && matches!(v,48..=57))) {
        return None;
    }
    if active {
        let k=match v{
            8=>Some(Key::Back),13=>Some(Key::Enter),27=>Some(Key::Esc),33=>Some(Key::Prev),
            34=>Some(Key::Next),35=>Some(Key::End),36=>Some(Key::Home),37=>Some(Key::Left),38=>Some(Key::Up),
            39=>Some(Key::Right),40=>Some(Key::Down),46=>Some(Key::Delete),_=>None
        };
        if k.is_some(){return k}
    }
    // Some editors drop a passed-through space in Chinese mode.
    if v==32{return Some(Key::Space)}
    let c=match v{
        65..=90=>if sh{v as u8 as char}else{(v as u8+32) as char},
        48..=57=>if sh{b")!@#$%^&*("[v-48] as char}else{v as u8 as char},
        96..=105=>(v as u8-48) as char,
        106..=111=>return Some(Key::Numpad(b"*+,-./"[v-106] as char)),
        186..=192=>(if sh{b":+<_>?~"[v-186]}else{b";=,-./\x60"[v-186]}) as char,
        219..=222=>(if sh{b"{|}\""[v-219]}else{b"[\\]'"[v-219]}) as char,
        _=>return None,
    };
    Some(Key::Char(c))
}
impl ITfKeyEventSink_Impl for Service_Impl{
    fn OnSetFocus(&self,f:BOOL)->Result<()>{if f.as_bool(){self.state.focus();}else{self.state.reset();} Ok(())}
    fn OnTestKeyDown(&self,c:Ref<ITfContext>,w:WPARAM,_:LPARAM)->Result<BOOL>{
        if !shift(w.0){self.state.tap.replace(ShiftTap::default());}
        let key = translate(&self.state, w.0);
        // Fallback for controls that cannot expose text to the left of the caret.
        if !shift(w.0) && !matches!(key, Some(Key::Char('.' | ':'))) {
            self.state.last_digit.set(key.is_none() && !pressed(VK_CONTROL)
                && !pressed(VK_MENU) && matches!(w.0, 48..=57 | 96..=105));
        }
        Ok(BOOL::from(c.as_ref().is_some() && (shift(w.0) || key.is_some())))
    }
    fn OnTestKeyUp(&self,_:Ref<ITfContext>,w:WPARAM,_:LPARAM)->Result<BOOL>{Ok((shift(w.0)&&self.state.tap.borrow().pending()).into())}
    fn OnKeyDown(&self,c:Ref<ITfContext>,w:WPARAM,l:LPARAM)->Result<BOOL>{
        let s=&self.state;
        s.tap.borrow_mut().down(shift(w.0),pressed(VK_CONTROL)||pressed(VK_MENU)||pressed(VK_LWIN)||pressed(VK_RWIN),l.0&(1<<30)!=0);
        if let Some(k)=translate(s,w.0){return Ok(s.key(c.ok()?,k).into())}
        Ok(false.into())
    }
    fn OnKeyUp(&self,c:Ref<ITfContext>,w:WPARAM,_:LPARAM)->Result<BOOL>{
        if shift(w.0)&&self.state.tap.borrow_mut().release(){self.state.key(c.ok()?,Key::Shift);}
        Ok(false.into())
    }
    fn OnPreservedKey(&self,_:Ref<ITfContext>,_:*const GUID)->Result<BOOL>{Ok(false.into())}
}
