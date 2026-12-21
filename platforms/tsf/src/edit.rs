use super::*;
#[implement(ITfEditSession)]
pub(super) struct Finish(pub ITfComposition);
impl ITfEditSession_Impl for Finish_Impl{
    fn DoEditSession(&self,ec:u32)->Result<()>{
        unsafe{
            if let Ok(range)=self.0.GetRange(){let _=range.SetText(ec,0,&[]);}
            self.0.EndComposition(ec)
        }
    }
}
#[implement(ITfCompositionSink)]
struct End(Weak<State>);
impl ITfCompositionSink_Impl for End_Impl{
    fn OnCompositionTerminated(&self,_:u32,c:Ref<ITfComposition>)->Result<()>{
        if let Some(s)=self.0.upgrade() && s.composition.borrow().as_ref()==c.as_ref(){
            s.composition.take();s.reset();
        } Ok(())
    }
}
#[implement(ITfTextLayoutSink)]
pub(super) struct Layout(pub Weak<State>);
impl ITfTextLayoutSink_Impl for Layout_Impl{
    fn OnLayoutChange(&self,c:Ref<ITfContext>,code:TfLayoutCode,_:Ref<ITfContextView>)->Result<()>{
        if let Some(s)=self.0.upgrade() && !s.busy.get() && s.composition.borrow().is_some() && s.context.borrow().as_ref()==c.as_ref(){
            if code==TF_LC_DESTROY{s.ask(Action::Hide);return Ok(())}
            let ctx=c.ok()?;
            let obj:ITfEditSession=Edit{state:s.clone(),ctx:ctx.clone(),generation:s.session.get(),key:None}.into();
            unsafe{let _=ctx.RequestEditSession(s.tid.get(),&obj,TF_ES_READ|TF_ES_ASYNC);}
        }Ok(())
    }
}
unsafe fn private(ctx:&ITfContext,ec:u32)->bool{
    if let Ok(cm)=ctx.cast::<ITfCompartmentMgr>() {
        for property in [GUID_COMPARTMENT_EMPTYCONTEXT,GUID_COMPARTMENT_KEYBOARD_DISABLED]{
            if let Ok(comp)=cm.GetCompartment(&property) && let Ok(v)=comp.GetValue() && i32::try_from(&v).is_ok_and(|x|x!=0) {return true;}
        }
    }
    if ctx.GetStatus().is_ok_and(|x|x.dwDynamicFlags&TF_SD_READONLY!=0){return true}
    if let Ok(p)=ctx.GetAppProperty(&GUID_PROP_INPUTSCOPE) && let Ok(range)=ctx.GetStart(ec)
        && let Ok(v)=p.GetValue(ec,&range) && let Ok(u)=IUnknown::try_from(&v) && let Ok(scope)=u.cast::<ITfInputScope>(){
        let mut a=std::ptr::null_mut();let mut n=0;
        if scope.GetInputScopes(&mut a,&mut n).is_ok()&&!a.is_null(){
            let deny=std::slice::from_raw_parts(a,n as usize).iter().any(|i|matches!(*i,IS_PASSWORD|IS_PRIVATE|IS_NUMERIC_PASSWORD|IS_NUMERIC_PIN|IS_ALPHANUMERIC_PIN|IS_ALPHANUMERIC_PIN_SET));
            CoTaskMemFree(Some(a.cast()));return deny
        }
    }false
}
// Check only the immediately preceding UTF-16 unit, inside the existing edit
// session and after input-scope checks. No surrounding text leaves this host.
unsafe fn preceded_by_digit(ctx: &ITfContext, ec: u32) -> Result<bool> {
    let mut sel = TF_SELECTION::default();
    let mut fetched = 0;
    ctx.GetSelection(ec, TF_DEFAULT_SELECTION, std::slice::from_mut(&mut sel), &mut fetched)?;
    let range = ManuallyDrop::into_inner(sel.range).ok_or(Error::from(E_FAIL))?;
    range.Collapse(ec, TF_ANCHOR_START)?;
    let mut moved = 0;
    range.ShiftStart(ec, -1, &mut moved, std::ptr::null())?;
    if moved == 0 { return Ok(false); }
    let mut text = [0u16];
    let mut read = 0;
    range.GetText(ec, 0, &mut text, &mut read)?;
    Ok(read == 1 && (48..=57).contains(&text[0]))
}

// Check only the immediately preceding UTF-16 unit for ASCII path/identifier chars
// so typing `/` inside a path or word never opens slash template mode.
unsafe fn preceded_by_path_char(ctx: &ITfContext, ec: u32) -> Result<bool> {
    let mut sel = TF_SELECTION::default();
    let mut fetched = 0;
    ctx.GetSelection(ec, TF_DEFAULT_SELECTION, std::slice::from_mut(&mut sel), &mut fetched)?;
    let range = ManuallyDrop::into_inner(sel.range).ok_or(Error::from(E_FAIL))?;
    range.Collapse(ec, TF_ANCHOR_START)?;
    let mut moved = 0;
    range.ShiftStart(ec, -1, &mut moved, std::ptr::null())?;
    if moved == 0 { return Ok(false); }
    let mut text = [0u16];
    let mut read = 0;
    range.GetText(ec, 0, &mut text, &mut read)?;
    if read != 1 || text[0] > 127 { return Ok(false); }
    let b = text[0] as u8;
    Ok(b.is_ascii_alphanumeric() || matches!(b, b'.' | b':' | b'/' | b'\\' | b'_' | b'-' | b'~'))
}

// Check only whether the immediately preceding <=24 UTF-16 units end with an IPv4 or IPv4:port.
// No surrounding text leaves this host.
unsafe fn preceded_by_ip(ctx: &ITfContext, ec: u32) -> Result<bool> {
    let mut sel = TF_SELECTION::default();
    let mut fetched = 0;
    ctx.GetSelection(ec, TF_DEFAULT_SELECTION, std::slice::from_mut(&mut sel), &mut fetched)?;
    let range = ManuallyDrop::into_inner(sel.range).ok_or(Error::from(E_FAIL))?;
    range.Collapse(ec, TF_ANCHOR_START)?;
    let mut moved = 0;
    range.ShiftStart(ec, -24, &mut moved, std::ptr::null())?;
    if moved == 0 { return Ok(false); }
    let mut buf = [0u16; 24];
    let mut read = 0;
    range.GetText(ec, 0, &mut buf, &mut read)?;
    let text = String::from_utf16_lossy(&buf[..read as usize]);
    Ok(ends_with_ipv4_or_port(&text))
}

#[implement(ITfEditSession)]
pub(super) struct Edit{pub state:Rc<State>,pub ctx:ITfContext,pub generation:u64,pub key:Option<Key>}
impl ITfEditSession_Impl for Edit_Impl{
    fn DoEditSession(&self,ec:u32)->Result<()>{unsafe{
        let s=&self.state;
        if s.session.get()!=self.generation{return Ok(())}
        let mut skip_layout_query = false;
        if let Some(k)=self.key.clone(){
            if private(&self.ctx,ec){s.current.replace(Frame::default());return Ok(())}
            let k = match k {
                Key::Char(c @ ('.' | ':')) if s.current.borrow().preedit.is_empty() => {
                    let fallback = s.last_digit.replace(false);
                    if preceded_by_digit(&self.ctx, ec).unwrap_or(fallback) {
                        Key::Numpad(c)
                    } else { k }
                }
                Key::Char('/') if s.current.borrow().preedit.is_empty() => {
                    if preceded_by_ip(&self.ctx, ec).unwrap_or(false) {
                        Key::LiteralSlash
                    } else if preceded_by_path_char(&self.ctx, ec).unwrap_or(false) {
                        Key::PathSlash
                    } else { k }
                }
                _ => k,
            };
            let f=s.ask(Action::Input(k)).ok_or(Error::from(E_FAIL))?;
            let text_same={
                let prev=s.current.borrow();
                f.commit.is_empty()
                    && !f.preedit.is_empty()
                    && s.composition.borrow().is_some()
                    && prev.preedit==f.preedit
                    && prev.caret==f.caret
            };
            skip_layout_query = text_same;
            let eaten=f.eaten;
            let has_ui=!f.choices.is_empty() || f.emoji;
            let needs_write=!text_same
                && (!f.commit.is_empty() || !f.preedit.is_empty() || s.composition.borrow().is_some());
            let write_buf=needs_write.then(||{
                let composing=!f.preedit.is_empty();
                let text=if composing{f.preedit.encode_utf16().collect::<Vec<u16>>()}else{f.commit.encode_utf16().collect::<Vec<u16>>()};
                let caret_pos=if composing{Some(f.caret)}else{f.commit_caret};
                (composing,text,caret_pos)
            });
            s.set_frame(f);
            if !eaten{return Ok(())}
            if let Some((composing,text,caret))=write_buf{
                self.write(ec,composing,&text,caret)?;
            }
            if !has_ui{s.end_ui();return Ok(())}
            ui::publish(s);
        }
        if s.visible.get() && let Some(comp)=s.composition.borrow().clone(){
            if skip_layout_query && let Some(old) = s.last.get() {
                s.ask(Action::Show(old));
                return Ok(());
            }
            let view=self.ctx.GetActiveView()?;
            let hwnd=view.GetWnd().ok().filter(|h|!h.is_invalid()).unwrap_or_else(||GetFocus());
            let range=comp.GetRange()?;
            let mut rect=RECT::default();let mut clipped=BOOL::default();
            let _=view.GetTextExt(ec,&range,&mut rect,&mut clipped);
            if rect.bottom<=rect.top{
                if let Some(old)=s.last.get(){s.ask(Action::Show(old));return Ok(())}
                let mut info=GUITHREADINFO{cbSize:std::mem::size_of::<GUITHREADINFO>() as _,..Default::default()};
                if GetGUIThreadInfo(0,&mut info).is_ok() && !info.hwndCaret.is_invalid(){
                    let mut p=POINT{x:info.rcCaret.left,y:info.rcCaret.top};
                    let _=windows::Win32::Graphics::Gdi::ClientToScreen(info.hwndCaret,&mut p);
                    rect.left=p.x;rect.top=p.y;rect.bottom=p.y+(info.rcCaret.bottom-info.rcCaret.top).max(16);
                }else if let Ok(bounds)=view.GetScreenExt(){rect=bounds;rect.bottom=rect.top+24;}
                else{return Ok(())}
            }
            let anchor=Anchor{owner:hwnd.0 as i64,sink:s.sink.get().0 as i64,left:rect.left,top:rect.top,bottom:rect.bottom};
            s.last.set(Some(anchor));s.ask(Action::Show(anchor));
        }
        Ok(())
    }}
}
impl Edit_Impl {
    unsafe fn write(&self,ec:u32,composing:bool,text:&[u16],caret_pos:Option<i32>)->Result<()>{
        let s=&self.state;
        let old=s.composition.borrow().clone();
        let comp=if let Some(old)=old{old}else{
            let insert=self.ctx.cast::<ITfInsertAtSelection>()?;
            if !composing {
                // RichEdit may keep the caret at the start of the returned range.
                // Move it explicitly so adjacent punctuation keeps its input order,
                // or place it at the template's `{{cursor}}` offset when requested.
                let caret = insert.InsertTextAtSelection(ec, INSERT_TEXT_AT_SELECTION_FLAGS(0), text)?;
                if let Some(pos) = caret_pos {
                    let mut moved = 0;
                    caret.Collapse(ec, TF_ANCHOR_START)?;
                    caret.ShiftStart(ec, pos, &mut moved, std::ptr::null())?;
                    caret.Collapse(ec, TF_ANCHOR_START)?;
                } else {
                    caret.Collapse(ec, TF_ANCHOR_END)?;
                }
                return self.set_caret(ec, caret);
            }
            let selection=insert.InsertTextAtSelection(ec,TF_IAS_QUERYONLY,&[])?;
            let sink:ITfCompositionSink=End(Rc::downgrade(s)).into();
            let comp=self.ctx.cast::<ITfContextComposition>()?.StartComposition(ec,&selection,&sink)?;
            s.composition.replace(Some(comp.clone()));comp
        };
        let range=comp.GetRange()?;range.SetText(ec,0,text)?;
        let caret=comp.GetRange()?;
        if let Some(pos) = caret_pos {
            let mut moved = 0;
            caret.ShiftStart(ec, pos, &mut moved, std::ptr::null())?;
            caret.Collapse(ec, TF_ANCHOR_START)?;
        } else {
            caret.Collapse(ec, TF_ANCHOR_END)?;
        }
        let result = self.set_caret(ec, caret);
        if !composing{s.composition.take();comp.EndComposition(ec)?;}
        result
    }

    unsafe fn set_caret(&self, ec: u32, caret: ITfRange) -> Result<()> {
        let mut sel = TF_SELECTION {
            range: ManuallyDrop::new(Some(caret)),
            style: TF_SELECTIONSTYLE { ase: TF_AE_NONE, fInterimChar: false.into() },
        };
        let result = self.ctx.SetSelection(ec, std::slice::from_ref(&sel));
        ManuallyDrop::drop(&mut sel.range);
        result
    }
}


