use std::{ffi::{CStr,CString,c_char},collections::HashMap,fs,rc::Rc};
use suyan_core::*;
use anyhow::{Result,ensure};
mod emoji;
mod emoji_aliases;
mod learning;
mod literal;
mod mixed;
mod templates;
pub use emoji::{configure_emoji_history, emoji_history_dirty, flush_emoji_history};
pub use learning::{
    configure_mixed_learning, flush_mixed_learning, mixed_learning_dirty, reload_mixed_learning,
};

unsafe extern "C" {
    fn sy_start(shared:*const c_char,user:*const c_char);
    fn sy_stop();
    fn sy_new(fuzzy:i32,learn:i32)->usize;
    fn sy_free(id:usize);
    fn sy_key(id:usize,k:i32)->i32;
    fn sy_raw(id:usize)->*const c_char;
    fn sy_clear(id:usize);
    fn sy_set_input(id:usize,input:*const c_char)->i32;
    fn sy_pick(id:usize,n:i32)->i32;
    fn sy_snapshot(id:usize,start:i32,count:i32,out:*mut std::ffi::c_void,cb:extern "C" fn(*mut std::ffi::c_void,i32,*const c_char,i32));
}
unsafe fn string(p:*const c_char)->String {
    if p.is_null(){String::new()}else{unsafe{CStr::from_ptr(p)}.to_string_lossy().into_owned()}
}
extern "C" fn receive(ptr:*mut std::ffi::c_void,kind:i32,p:*const c_char,caret:i32){
    let f=unsafe{&mut *ptr.cast::<Frame>()};
    match kind {
        0=>f.commit=unsafe{string(p)},
        1=>{let s=unsafe{string(p)};f.caret=s.get(..caret as usize).unwrap_or(&s).encode_utf16().count() as i32; f.preedit=s;}
        3=>f.more=caret!=0,
        _=>f.choices.push(unsafe{string(p)})
    }
}
// Drop the shared scratch session before shutting down the native library.
struct Runtime {
    mixed: std::cell::RefCell<mixed::Decoder>,
    _shutdown: Shutdown,
}
struct Shutdown;
impl Drop for Shutdown{fn drop(&mut self){unsafe{sy_stop()}}}
#[derive(Clone, Debug, PartialEq, Eq)]
struct WordEntry {
    text: String,
    is_template: bool,
}

// Prepared without a Runtime or Rime handles, so indexing can run on a pipe
// worker. Sessions share the finished, immutable snapshot on the broker thread.
pub struct WordIndex {
    words: HashMap<String, Vec<WordEntry>>,
    slash_templates: Vec<templates::SlashTemplate>,
}
impl WordIndex {
    pub fn load() -> std::io::Result<Self> {
        let phrases = match fs::read_to_string(home().join("phrases.tsv")) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        Ok(Self::build(&phrases, dictionaries::load()?))
    }

    fn build(phrases: &str, sources: Vec<(std::path::PathBuf, dictionaries::Dictionary)>) -> Self {
        let mut words: HashMap<String, Vec<WordEntry>> = HashMap::new();
        let mut slash_map: HashMap<String, String> = HashMap::new();
        for line in include_str!("../../../resources/technical.tsv").lines() {
            if let Some((a, b)) = parse_phrase(line) {
                words.insert(
                    a.to_string(),
                    vec![WordEntry {
                        text: b.to_string(),
                        is_template: false,
                    }],
                );
            }
        }
        for line in phrases.lines() {
            if let Some((code, body)) = parse_phrase_entry(line) {
                if is_slash_code(&code) {
                    slash_map.insert(code, body);
                } else {
                    let is_template = has_template_features(&body);
                    words.insert(
                        code,
                        vec![WordEntry {
                            text: body,
                            is_template,
                        }],
                    );
                }
            }
        }
        let mut slash_templates: Vec<templates::SlashTemplate> = slash_map
            .into_iter()
            .map(|(code, text)| templates::SlashTemplate { code, text })
            .collect();
        slash_templates.sort_by(|a, b| a.code.cmp(&b.code));
        // Explicit short codes take precedence. Deduplicate across sources without cloning every entry twice.
        let extra_entries: usize = sources.iter().map(|(_, s)| s.entries.len()).sum();
        words.reserve(extra_entries);
        for (_, source) in sources {
            for (key, value) in source.entries {
                let list = words.entry(key).or_default();
                if !list.iter().any(|existing| existing.text == value) {
                    list.push(WordEntry {
                        text: value,
                        is_template: false,
                    });
                }
            }
        }
        Self {
            words,
            slash_templates,
        }
    }
}

fn schema(cfg: &Settings) -> (u8, bool) {
    (cfg.fuzzy_mask(), cfg.learning)
}

fn session_changed(a: &Settings, b: &Settings) -> bool {
    schema(a) != schema(b) || a.page != b.page
        || a.chinese_punctuation != b.chinese_punctuation || a.emoji_picker != b.emoji_picker
        || a.literal_protection != b.literal_protection
        || a.domain_packs != b.domain_packs
        || a.mixed_learning != b.mixed_learning
        || a.slash_templates != b.slash_templates
}

pub struct Engine {rt:Rc<Runtime>,pub settings:Settings,words:Rc<WordIndex>}
impl Engine{
    pub fn open()->Result<Self>{
        static STARTED:std::sync::OnceLock<()>=std::sync::OnceLock::new();
        let root=std::env::var_os("SUYAN_DATA").map(std::path::PathBuf::from).unwrap_or_else(||beside("data"));
        ensure!(root.join("build/suyan.prism.bin").is_file(),"Missing suyan dictionary: {}",root.display());
        let user=home().join("rime");fs::create_dir_all(&user)?;
        let shared=CString::new(root.to_string_lossy().as_bytes())?;
        let user=CString::new(user.to_string_lossy().as_bytes())?;
        ensure!(STARTED.set(()).is_ok(),"Rime already initialized");
        unsafe{sy_start(shared.as_ptr(),user.as_ptr())};
        let settings = Settings::load();
        configure_emoji_history(settings.emoji_history);
        reload_mixed_learning(settings.mixed_learning);
        // Startup keeps healthy sources usable even if one source cannot be read.
        // Explicit reloads are strict and leave the active snapshot intact on error.
        let words = WordIndex::build(
            &fs::read_to_string(home().join("phrases.tsv")).unwrap_or_default(),
            dictionaries::load().unwrap_or_default(),
        );
        let rt=Rc::new(Runtime{mixed:std::cell::RefCell::new(mixed::Decoder::new()),_shutdown:Shutdown});
        Ok(Self{rt,settings,words:Rc::new(words)})
    }
    pub fn reload(&mut self) {
        if let Ok(words) = WordIndex::load() {
            *self = self.reconfigured(Settings::load(), Some(words));
            configure_emoji_history(self.settings.emoji_history);
            reload_mixed_learning(self.settings.mixed_learning);
        }
    }
    pub fn reconfigured(&self, settings: Settings, words: Option<WordIndex>) -> Self {
        Self {
            rt: self.rt.clone(),
            settings,
            words: words.map(Rc::new).unwrap_or_else(|| self.words.clone()),
        }
    }
    pub fn changes_sessions(&self, old: &Self) -> bool {
        !Rc::ptr_eq(&self.words, &old.words) || session_changed(&self.settings, &old.settings)
    }
    pub fn prepare_update(&self, session: &Session) -> Result<SessionUpdate> {
        let native = if schema(&self.settings) != session.schema {
            Some(Box::new(self.session(session.english)?))
        } else { None };
        Ok(SessionUpdate { native, cfg: self.settings.clone(), words: self.words.clone() })
    }
    pub fn session(&self,english:bool)->Result<Session>{
        let cfg=&self.settings;let id=unsafe{sy_new(cfg.fuzzy_mask().into(),cfg.learning.into())};
        ensure!(id!=0,"Rime could not load suyan.schema");
        // Ask an separate, unmodified session for the best strict spelling.
        // Only the main session owns the candidate selection and learns from it.
        let exact = if cfg.fuzzy_mask()!=0 {unsafe{sy_new(0,cfg.learning.into())}} else {0};
        if cfg.fuzzy_mask()!=0 && exact==0 {
            unsafe{sy_free(id)};
            anyhow::bail!("Unable to load the exact spelling schema");
        }
        Ok(Session{_rt:self.rt.clone(),id,exact,schema:schema(cfg),exact_raw:String::new(),promoted:0,words:self.words.clone(),page_size:cfg.page,english,punct_default:cfg.chinese_punctuation,wide:false,
            chinese:cfg.chinese_punctuation,emoji_enabled:cfg.emoji_picker,emoji:emoji::EmojiSession::default(),
            literal_enabled:cfg.literal_protection,domain_packs:cfg.domain_packs,mixed_learning:cfg.mixed_learning,
            slash_templates:cfg.slash_templates,in_terminal:false,slash:templates::SlashSession::default(),
            literal:None,edit:None,injected:0..0,recent_ascii:String::new(),
            frame:Frame{english,..Default::default()},prefix:0,digit:false,quote:[false;2]})
    }
}
pub struct Session {
    _rt:Rc<Runtime>, id:usize, exact:usize, exact_raw:String, promoted:usize, page_size:usize, schema:(u8,bool), words:Rc<WordIndex>,
    punct_default:bool, english:bool,wide:bool,chinese:bool,emoji_enabled:bool,emoji:emoji::EmojiSession,
    literal_enabled:bool,domain_packs:DomainPacks,mixed_learning:bool,
    slash_templates:bool,in_terminal:bool,slash:templates::SlashSession,
    literal:Option<literal::LiteralSession>,edit:Option<mixed::Edit>,injected:std::ops::Range<usize>,recent_ascii:String,
    prefix:usize,digit:bool,quote:[bool;2],pub frame:Frame
}
pub struct SessionUpdate {
    native: Option<Box<Session>>,
    cfg: Settings,
    words: Rc<WordIndex>,
}
impl SessionUpdate {
    // Apply only at a composition boundary. In particular, Shift may have
    // changed the active language between preparing this update and applying it.
    pub fn apply(self, s: &mut Session) {
        debug_assert!(s.frame.preedit.is_empty());
        if let Some(mut fresh) = self.native {
            std::mem::swap(&mut s.id, &mut fresh.id);
            std::mem::swap(&mut s.exact, &mut fresh.exact);
            s.schema = fresh.schema;
            s.exact_raw.clear();
        }
        s.words = self.words;
        s.page_size = self.cfg.page;
        s.emoji_enabled = self.cfg.emoji_picker;
        s.literal_enabled = self.cfg.literal_protection;
        s.domain_packs = self.cfg.domain_packs;
        s.mixed_learning = self.cfg.mixed_learning;
        s.slash_templates = self.cfg.slash_templates;
        if s.punct_default != self.cfg.chinese_punctuation {
            s.punct_default = self.cfg.chinese_punctuation;
            s.chinese = s.punct_default;
        }
    }
}
impl Drop for Session{fn drop(&mut self){unsafe{
    sy_free(self.id);
    if self.exact!=0 {sy_free(self.exact);}
}}}
impl Session{
    pub fn reset(&mut self,english:bool){self.english=english;self.chinese=self.punct_default;self.wide=false;self.digit=false;self.quote=[false;2];self.emoji.close();self.slash.close();self.literal=None;self.injected=0..0;self.recent_ascii.clear();self.frame=self.finish(String::new());}
    pub fn set_app_context(&mut self, app: &str) {
        self.in_terminal = is_terminal_app(app);
    }
    pub fn in_terminal(&self) -> bool { self.in_terminal }
    pub fn set_english(&mut self, english: bool) {
        debug_assert!(self.frame.preedit.is_empty());
        self.english = english;
        self.frame.english = english;
    }
    pub fn is_english(&self) -> bool { self.english }
    pub fn emoji_panel(&self)->Option<EmojiPanel>{self.emoji.panel()}
    fn emoji_frame(&self)->Frame{
        let preedit=self.emoji.preedit();
        let caret=preedit.encode_utf16().count() as i32;
        Frame{eaten:true,english:self.english,wide:self.wide,emoji:true,preedit,caret,..Default::default()}
    }
    pub fn raw(&self)->String{unsafe{string(sy_raw(self.id))}}
    fn raw_len(&self)->usize{
        unsafe{let p=sy_raw(self.id);if p.is_null(){0}else{CStr::from_ptr(p).to_bytes().len()}}
    }
    fn may_trigger_fuzzy(mask: u8, raw: &str) -> bool {
        raw.bytes().any(|b| {
            (mask & 1 != 0 && matches!(b, b'z' | b'c' | b's'))
                || (mask & 2 != 0 && b == b'n')
                || (mask & 4 != 0 && matches!(b, b'n' | b'l'))
        })
    }
    fn exact_rank(&mut self,raw:&str,f:&Frame)->usize {
        if self.exact==0 || self.prefix!=0 || f.choices.len()<2 ||
            !Self::may_trigger_fuzzy(self.schema.0, raw) ||
            !raw.bytes().any(|c| b"aeiouv".contains(&c)) || !raw.bytes().all(|c|c.is_ascii_lowercase() || c==b'\'') ||
            !f.preedit.is_ascii() {return 0;}
        let mut strict=Frame::default();
        unsafe {
            if self.exact_raw != raw {
                if raw.len()==self.exact_raw.len()+1 && raw.starts_with(&self.exact_raw) {
                    sy_key(self.exact, raw.as_bytes()[raw.len()-1] as i32);
                    self.exact_raw.push(raw.as_bytes()[raw.len()-1] as char);
                } else if self.exact_raw.len()==raw.len()+1 && self.exact_raw.starts_with(raw) {
                    sy_key(self.exact, 0xff08);
                    self.exact_raw.pop();
                } else {
                    let Ok(input)=CString::new(raw) else {return 0;};
                    if sy_set_input(self.exact,input.as_ptr())==0 {self.exact_raw.clear();return 0;}
                    self.exact_raw.clear();
                    self.exact_raw.push_str(raw);
                }
            }
            sy_snapshot(self.exact,0,1,std::ptr::from_mut(&mut strict).cast(),receive);
        }
        let Some(best)=strict.choices.first() else {return 0;};
        // A short exact prefix must not displace a whole fuzzy word or sentence.
        if best.chars().count()<f.choices[0].chars().count() {return 0;}
        f.choices.iter().position(|c|c==best).unwrap_or(0)
    }
    fn snapshot(&mut self,page:usize,sel:usize)->Frame{
        let mut f=Frame{english:self.english,eaten:true,page,selected:sel,..Default::default()};
        let raw=unsafe{let p=sy_raw(self.id);if p.is_null(){String::new()}else{CStr::from_ptr(p).to_string_lossy().into_owned()}};
        if raw.is_empty() && self.exact!=0 && !self.exact_raw.is_empty() {
            unsafe{sy_clear(self.exact);}
            self.exact_raw.clear();
        }
        let words=self.words.words.get(raw.as_str()).map(Vec::as_slice).unwrap_or_default();
        if page==0 {
            self.prefix=words.len();
            self.injected=0..0;
        }
        let lit_shift=self.injected.len();
        let offset=(page*self.page_size).saturating_sub(lit_shift);
        let start=offset.saturating_sub(self.prefix);
        unsafe{sy_snapshot(self.id,start as i32,self.page_size as i32+1,std::ptr::from_mut(&mut f).cast(),receive)}
        if page==0 && self.prefix==1 && words.first().is_some_and(|w| !w.is_template && f.choices.first().map(String::as_str)==Some(w.text.as_str())){
            self.prefix=0;
        }
        if offset<self.prefix {
            let now=TemplateNow::local();
            f.choices.splice(0..0,words[offset..].iter().take(self.page_size+1).map(|w|{
                if w.is_template { preview_template(&w.text, now, 36) } else { w.text.clone() }
            }));
        }
        f.more=f.more || f.choices.len()>self.page_size;
        f.choices.truncate(self.page_size);
        self.promoted = if page==0 && self.exact!=0 {
            self.exact_rank(&raw,&f)
        } else {0};
        if self.promoted>0 {f.choices[..=self.promoted].rotate_right(1);}
        // Keep native choices reachable, including those pushed onto the next page.
        if page==0 && !f.preedit.is_empty() && f.preedit.is_ascii() {
            let mut learned = if self.prefix==0 && self.mixed_learning {
                learning::lookup(&raw)
            } else {
                Vec::new()
            };
            if self.prefix==0 && self.promoted==0 && let Some(top)=learned.first()
                && let Some(idx)=f.choices.iter().position(|c|c==top)
            {
                if idx>0 {
                    f.choices[..=idx].rotate_right(1);
                    self.promoted=idx;
                }
                learned.remove(0);
            }
            learned.retain(|s| !f.choices.contains(s));

            let mixed=if self.prefix==0 {
                self._rt.mixed.borrow_mut().compose(&raw,&f.choices,self.domain_packs)
            } else { None };
            f.mixed_edit=mixed.as_ref().is_some_and(|(_,v)|v.iter().any(|s|!s.is_ascii()));
            let pack_extra=if self.prefix==0 && mixed.is_none() && self.domain_packs.any_enabled() {
                let lower=raw.to_ascii_lowercase();
                lookup_pack_term(self.domain_packs,&lower).and_then(|term|{
                    if f.choices.iter().any(|c|c==term.canonical) {
                        return None;
                    }
                    let pos=if term.priority==PackPriority::Primary {
                        0
                    } else {
                        usize::from(!f.choices.is_empty())
                    };
                    Some((pos,vec![term.canonical.to_owned()]))
                })
            } else { None };
            let extra=if !learned.is_empty() {
                let mut merged=learned;
                if let Some((_,items))=mixed {
                    for s in items {
                        if !merged.contains(&s) && !f.choices.contains(&s) {
                            merged.push(s);
                        }
                    }
                } else if let Some((_,items))=pack_extra {
                    for s in items {
                        if !merged.contains(&s) && !f.choices.contains(&s) {
                            merged.push(s);
                        }
                    }
                }
                Some((0,merged))
            } else {
                mixed.or(pack_extra).or_else(|| {
                    if !self.literal_enabled {return None;}
                    literal::should_inject_literal_candidate(&raw,self.prefix>0,&f.choices)
                        .map(|idx|(idx,vec![raw]))
                })
            };
            if let Some((idx,mut texts))=extra {
                let pos=idx.min(f.choices.len());
                texts.truncate(self.page_size.saturating_sub(pos.max(1)));
                if !texts.is_empty() {
                    // A native promotion must never cross the page boundary.
                    if self.promoted>0 && self.promoted+texts.len()>=self.page_size {
                        f.choices[..=self.promoted].rotate_left(1);
                        self.promoted=0;
                    }
                    self.injected=pos..pos+texts.len();
                    f.choices.splice(pos..pos,texts);
                    f.more |= f.choices.len()>self.page_size;
                    f.choices.truncate(self.page_size);
                }
            }
        }
        f.selected=f.selected.min(f.choices.len().saturating_sub(1));
        f
    }
    fn choose_with_env<C: FnOnce() -> Option<String>>(&mut self,k:usize,now:TemplateNow,read_clipboard:C)->Frame{
        if k>=self.frame.choices.len(){return self.frame.clone();}
        let raw_before=self.raw();
        if self.frame.page==0 && self.injected.contains(&k) {
            let text=self.frame.choices[k].clone();
            if self.mixed_learning {learning::record(&raw_before,&text);}
            return self.finish(text);
        }
        let k_adj=if self.frame.page==0 && k>=self.injected.end {k-self.injected.len()} else {k};
        // Convert the visual position back to the engine index on every selection path.
        let original=if self.frame.page==0 {
            if k_adj==0 {self.promoted} else if k_adj<=self.promoted {k_adj-1} else {k_adj}
        } else {
            k_adj
        };
        let lit_shift=if self.frame.page>0 {self.injected.len()} else {0};
        let pos=(self.frame.page*self.page_size).saturating_sub(lit_shift)+original;
        if pos<self.prefix {
            if let Some(entry)=self.words.words.get(raw_before.as_str()).and_then(|v|v.get(pos)){
                if entry.is_template {
                    let expanded=expand_template_with(&entry.text,now,read_clipboard);
                    return self.finish_with_caret(expanded.text,expanded.caret);
                }
                return self.finish(entry.text.clone());
            }
            return self.finish(self.frame.choices[k].clone());
        }
        unsafe{sy_pick(self.id,(pos-self.prefix) as i32);}
        let f=self.snapshot(0,0);
        if self.mixed_learning && f.preedit.is_empty() && !f.commit.is_empty() {
            learning::record(&raw_before,&f.commit);
        }
        f
    }
    fn finish(&mut self,text:String)->Frame{
        self.finish_with_caret(text,None)
    }
    fn finish_with_caret(&mut self,text:String,commit_caret:Option<i32>)->Frame{
        self.edit=None;
        self.literal=None;
        self.slash.close();
        self.injected=0..0;
        unsafe{
            sy_clear(self.id);
            if self.exact!=0 && !self.exact_raw.is_empty() {
                sy_clear(self.exact);
                self.exact_raw.clear();
            }
        }
        Frame{eaten:true,english:self.english,commit:text,commit_caret,..Default::default()}
    }
    fn track_recent_ascii(&mut self, ch: Option<char>) {
        match ch {
            Some(c) if c.is_ascii_digit() || matches!(c, '.' | ':') => {
                if self.recent_ascii.len() >= 32 {
                    self.recent_ascii.drain(..16);
                }
                self.recent_ascii.push(c);
            }
            _ => self.recent_ascii.clear(),
        }
    }
    fn punct(&mut self,c:char)->String{
        punct_char(self.chinese,self.wide,self.digit,&mut self.quote,c)
    }
    pub fn input(&mut self,key:Key)->Frame{
        self.input_with_env(key,TemplateNow::local(),read_system_clipboard)
    }
    pub fn input_with_env<C: FnOnce() -> Option<String>>(&mut self,key:Key,now:TemplateNow,read_clipboard:C)->Frame{
        use Key::*;
        self.frame.commit.clear();
        self.frame.commit_caret=None;
        if let Some(mut edit)=self.edit.take(){
            if matches!(key,Enter|Shift) {
                if matches!(key,Shift){self.english=!self.english;}
                else if self.mixed_learning {learning::record(&edit.raw,&edit.raw);}
                self.frame=self.finish(edit.raw);
                self.frame.wide=self.wide;
                return self.frame.clone()
            }
            if matches!(key,NextTab|PrevTab|Esc|Back|Space|Next|Prev|Up|Down|Pick(_)|Char('1'..='9'|'='|'-')){
                let f=edit.handle(&mut self._rt.mixed.borrow_mut(),&key,&self.frame,self.page_size,self.domain_packs);
                self.frame=if !f.commit.is_empty(){
                    if self.mixed_learning && !matches!(key,Esc) {
                        learning::record(&edit.raw,&f.commit);
                    }
                    let mut done=self.finish(f.commit);
                    done.wide=self.wide;
                    done
                }else if f.mixed_edit{
                    self.edit=Some(edit);
                    f
                }else{edit.original};
                return self.frame.clone()
            }
            // Resume normal input against the untouched original composition.
            self.frame=edit.original;
        }else if matches!(key,NextTab|PrevTab) && self.frame.mixed_edit {
            let raw=if self.literal.is_some(){self.frame.preedit.clone()}else{self.raw()};
            let edit=mixed::Edit::new(self.frame.clone(),raw);
            if let Some(f)=edit.render(&mut self._rt.mixed.borrow_mut(),0,self.page_size,self.domain_packs)
                && !f.preedit.is_empty(){
                self.edit=Some(edit);
                self.frame=f;
            }
            return self.frame.clone()
        }
        if self.emoji.is_active() {
            self.recent_ascii.clear();
            let f = match key {
                Width | Punctuation => {
                    if matches!(key, Width) { self.wide = !self.wide } else { self.chinese = !self.chinese }
                    self.emoji_frame()
                }
                _ => {
                    let (chinese, wide, digit, quote) = (self.chinese, self.wide, self.digit, &mut self.quote);
                    match self.emoji.handle(key, |c| punct_char(chinese, wide, digit, quote, c)) {
                        emoji::EmojiAction::Stay => self.emoji_frame(),
                        emoji::EmojiAction::Commit(text) => self.finish(text),
                        emoji::EmojiAction::ToggleEnglish(text) => {
                            self.english = !self.english;
                            self.finish(text)
                        }
                    }
                }
            };
            self.digit = false;
            let mut f = f;
            f.english = self.english;
            f.wide = self.wide;
            self.frame = f.clone();
            return f;
        }
        if self.slash.is_active() {
            self.recent_ascii.clear();
            let f = match key {
                Width | Punctuation => {
                    if matches!(key, Width) { self.wide = !self.wide } else { self.chinese = !self.chinese }
                    self.slash.frame(&self.words.slash_templates, self.page_size, self.english, self.wide, now)
                }
                _ => {
                    let (chinese, wide, digit, quote) = (self.chinese, self.wide, self.digit, &mut self.quote);
                    match self.slash.handle(key, &self.words.slash_templates, self.page_size, now, |c| punct_char(chinese, wide, digit, quote, c), read_clipboard) {
                        templates::SlashAction::Stay => {
                            self.slash.frame(&self.words.slash_templates, self.page_size, self.english, self.wide, now)
                        }
                        templates::SlashAction::Commit { text, caret } => self.finish_with_caret(text, caret),
                        templates::SlashAction::ToggleEnglish(text) => {
                            self.english = !self.english;
                            self.finish(text)
                        }
                        templates::SlashAction::EnterLiteralPath(buf) => {
                            if self.literal_enabled {
                                let lit = literal::LiteralSession::enter_path(buf);
                                let f = lit.frame(self.english, self.wide);
                                self.literal = Some(lit);
                                f
                            } else {
                                self.finish(buf)
                            }
                        }
                    }
                }
            };
            self.digit = false;
            let mut f = f;
            f.english = self.english;
            f.wide = self.wide;
            self.frame = f.clone();
            return f;
        }
        if self.literal.is_some() {
            self.recent_ascii.clear();
            let f = match key {
                Width | Punctuation => {
                    if matches!(key, Width) { self.wide = !self.wide } else { self.chinese = !self.chinese }
                    self.literal.as_ref().unwrap().frame(self.english, self.wide)
                }
                _ => {
                    let (chinese, wide, digit, quote) = (self.chinese, self.wide, self.digit, &mut self.quote);
                    let edited=matches!(key,Char(_)|Back|Delete|Numpad(_));
                    let is_cancel=matches!(key,Esc);
                    let lit_raw=self.literal.as_ref().unwrap().buf().to_owned();
                    let action = self.literal.as_mut().unwrap().handle(key, |c| punct_char(chinese, wide, digit, quote, c));
                    match action {
                        literal::LiteralAction::Stay => {
                            let lit=self.literal.as_mut().unwrap();
                            if edited {lit.refresh_mixed(&mut self._rt.mixed.borrow_mut(),self.domain_packs);}
                            lit.frame(self.english,self.wide)
                        },
                        literal::LiteralAction::Commit(text) => {
                            if self.mixed_learning && !is_cancel && !text.is_empty() {
                                learning::record(&lit_raw,&text);
                            }
                            self.finish(text)
                        },
                        literal::LiteralAction::ToggleEnglish(text) => {
                            self.english = !self.english;
                            self.finish(text)
                        }
                        literal::LiteralAction::RevertToRime(raw) => {
                            self.literal = None;
                            if let Ok(input) = CString::new(raw.as_str()) {
                                unsafe { sy_set_input(self.id, input.as_ptr()); }
                                self.snapshot(0, 0)
                            } else {
                                self.finish(String::new())
                            }
                        }
                    }
                }
            };
            self.digit = false;
            let mut f = f;
            f.english = self.english;
            f.wide = self.wide;
            self.frame = f.clone();
            return f;
        }
        let active=!self.frame.preedit.is_empty();
        if self.literal_enabled && !self.english && active && self.frame.preedit.is_ascii() {
            let raw = self.raw();
            let top_choice = self.frame.choices.first().map(String::as_str);
            let (chinese, wide, digit) = (self.chinese, self.wide, self.digit);
            let mut quote_preview = self.quote;
            if let Some(lit) = literal::LiteralSession::try_enter_from_composition(
                &raw,
                &key,
                top_choice,
                |c| punct_char(chinese, wide, digit, &mut quote_preview, c),
            ) {
                unsafe {
                    sy_clear(self.id);
                    if self.exact != 0 && !self.exact_raw.is_empty() {
                        sy_clear(self.exact);
                        self.exact_raw.clear();
                    }
                }
                self.injected=0..0;
                self.digit = false;
                self.recent_ascii.clear();
                let f = lit.frame(self.english, self.wide);
                self.literal = Some(lit);
                self.frame = f.clone();
                return f;
            }
        }
        let (p,s)=(self.frame.page,self.frame.selected);
        let pass=||Frame::default();
        let f=match key{
            Shift=>{let raw=self.raw();self.english=!self.english;self.finish(raw)}
            _ if self.english=>pass(),
            Width|Punctuation=>{if matches!(key,Width){self.wide=!self.wide}else{self.chinese=!self.chinese} self.frame.clone()}
            LiteralSlash if !active && self.literal_enabled => {
                let lit = literal::LiteralSession::enter_ip_slash();
                let f = lit.frame(self.english, self.wide);
                self.literal = Some(lit);
                f
            }
            LiteralSlash => self.finish("/".into()),
            PathSlash => self.finish("/".into()),
            Char('/') if !active && self.literal_enabled && ends_with_ipv4_or_port(&self.recent_ascii) => {
                let lit = literal::LiteralSession::enter_ip_slash();
                let f = lit.frame(self.english, self.wide);
                self.literal = Some(lit);
                f
            }
            Char('/') if !active && self.slash_templates && !self.in_terminal && !self.words.slash_templates.is_empty() && !self.digit && self.recent_ascii.is_empty() => {
                self.slash.open();
                self.slash.frame(&self.words.slash_templates, self.page_size, self.english, self.wide, now)
            }
            Char(':') if !active && !self.digit && self.emoji_enabled => {
                self.emoji.open();
                self.emoji_frame()
            }
            Esc if active=>self.finish(String::new()),
            Enter if active=>{
                let raw=self.raw();
                if self.mixed_learning {learning::record(&raw,&raw);}
                self.finish(raw)
            },
            Space if active=>if self.frame.choices.is_empty(){
                let raw=self.raw();
                if self.mixed_learning {learning::record(&raw,&raw);}
                self.finish(raw)
            }else{self.choose_with_env(s,now,read_clipboard)},
            Space=>self.finish(if self.wide{"　"}else{" "}.into()),
            Pick(k) if active=>self.choose_with_env(k,now,read_clipboard),
            Char('1'..='9') if active=>{let Char(c)=key else{unreachable!()};self.choose_with_env(c as usize-49,now,read_clipboard)}
            Next|Char('=') if active=>if self.frame.more{self.snapshot(p+1,0)}else{self.frame.clone()},
            Prev|Char('-') if active=>if p>0{self.snapshot(p-1,0)}else{let mut f=self.frame.clone();f.selected=0;f.eaten=true;f},
            Up if active=>if s==0&&p>0{self.snapshot(p-1,self.page_size-1)}else{let mut f=self.frame.clone();f.selected=s.saturating_sub(1).min(f.choices.len().saturating_sub(1));f.eaten=true;f},
            Down if active=>if s+1>=self.frame.choices.len()&&self.frame.more{self.snapshot(p+1,0)}else{let mut f=self.frame.clone();f.selected=(s+1).min(f.choices.len().saturating_sub(1));f.eaten=true;f},
            Char(c) if c.is_ascii_alphabetic()||(active&&c=='\'')=>{
                if self.raw_len()>=180 {self.frame.clone()}else{
                    let eaten=unsafe{sy_key(self.id,c as i32)}!=0;
                    let mut f=self.snapshot(0,0);f.eaten=eaten||!f.commit.is_empty()||!f.preedit.is_empty();f
                }
            }
            // Keep old, already loaded clients on their native idle-digit path.
            Char('0'..='9') if !active && !self.wide => pass(),
            Char(c) | Numpad(c)=>{
                let suffix=if matches!(key,Numpad(_)){c.to_string()}else{self.punct(c)};
                let mut text=String::new();
                if active{
                    let selected=self.choose_with_env(s,now,read_clipboard);text=selected.commit;
                    if text.is_empty(){text=self.raw();}
                    else if !selected.preedit.is_empty(){text.push_str(&selected.preedit);}
                }
                text.push_str(&suffix);self.finish(text)
            }
            Back|Left|Right|Home|End|Delete if active=>{
                let code=match key{Back=>0xff08,Left=>0xff51,Right=>0xff53,Home=>0xff50,End=>0xff57,_=>0xffff};
                unsafe{sy_key(self.id,code);}self.snapshot(0,0)
            }
            _=>pass()
        };
        self.digit=matches!(key,Char('0'..='9'))&&!active;
        if !active && !self.english && !f.emoji && f.preedit.is_empty() {
            match key {
                Char(c @ '0'..='9') if !self.wide => self.track_recent_ascii(Some(c)),
                Char(c @ ('.' | ':')) | Numpad(c @ ('.' | ':')) if f.commit == c.to_string() => {
                    self.track_recent_ascii(Some(c));
                }
                Width | Punctuation => {}
                _ => self.track_recent_ascii(None),
            }
        } else {
            self.track_recent_ascii(None);
        }
        let mut f=f;f.english=self.english;f.wide=self.wide;
        if matches!(key,Width|Punctuation)&&!self.english{f.eaten=true;}
        self.frame=f.clone();f
    }
}

fn punct_char(chinese: bool, wide: bool, digit: bool, quote: &mut [bool; 2], c: char) -> String {
    if chinese {
        let s = match c {
            '.' | ':' if digit => return c.to_string(),
            '.' => "。", ',' => "，", '!' => "！", '?' => "？", ';' => "；", ':' => "：",
            '(' => "（", ')' => "）", '[' => "【", ']' => "】", '\\' => "、", '<' => "《", '>' => "》",
            '^' => "……", '_' => "——", '$' => "￥", '~' => "～",
            '"' | '\'' => {
                let i = usize::from(c == '\'');
                quote[i] = !quote[i];
                match (i, quote[i]) { (0, true) => "“", (0, false) => "”", (_, true) => "‘", _ => "’" }
            }
            _ => "",
        };
        if !s.is_empty() { return s.to_owned(); }
    }
    if wide && c.is_ascii_graphic() {
        return char::from_u32(c as u32 + 0xfee0).unwrap_or(c).to_string();
    }
    c.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reload_scope_uses_effective_schema_not_appearance() {
        let old = Settings::default();
        let mut cfg = old.clone();
        cfg.font = 22;
        cfg.theme = Theme::Dark;
        cfg.remember = false;
        cfg.fuzzy_n_l = false; // fuzzy disabled, so this is not a schema change
        assert!(!session_changed(&old, &cfg));
        for change in [
            Settings { page: 9, ..cfg.clone() },
            Settings { chinese_punctuation: false, ..cfg.clone() },
            Settings { emoji_picker: false, ..cfg.clone() },
            Settings { literal_protection: false, ..cfg.clone() },
            Settings { domain_packs: DomainPacks { ai: true, ..DomainPacks::default() }, ..cfg.clone() },
            Settings { mixed_learning: false, ..cfg.clone() },
            Settings { slash_templates: false, ..cfg.clone() },
        ] {
            assert!(session_changed(&old, &change));
            assert_eq!(schema(&old), schema(&change));
        }
        assert_ne!(schema(&old), schema(&Settings { learning: false, ..cfg.clone() }));
        cfg.fuzzy = true;
        assert_ne!(schema(&old), schema(&cfg));
    }

    #[test]
    fn word_index_keeps_shortcuts_first_and_deduplicates_imports() {
        let source = || (std::path::PathBuf::new(), dictionaries::Dictionary {
            entries: vec![("abc".into(), "短语".into()), ("abc".into(), "额外".into())],
            ..Default::default()
        });
        let index = WordIndex::build("abc 短语\n/bug\tml:第一行\\n第二行", vec![source(), source()]);
        assert_eq!(index.words["abc"].iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["短语", "额外"]);
        assert_eq!(index.slash_templates.len(), 1);
        assert_eq!(index.slash_templates[0].code, "/bug");
        assert_eq!(index.slash_templates[0].text, "第一行\n第二行");
    }

    #[test]
    fn menu_reuse_navigation_and_fuzzy_exact_parity() -> Result<()> {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/data");
        let tmp = std::env::temp_dir().join(format!(
            "suyan-engine-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos()
        ));
        fs::create_dir(&tmp)?;
        unsafe {
            std::env::set_var("SUYAN_DATA", &root);
            std::env::set_var("SUYAN_HOME", &tmp);
        }
        // A missing dictionary or a failed Rime initialization is a failed test.
        let result = Engine::open().map(check_session);
        let _ = fs::remove_dir_all(tmp);
        result
    }

    fn check_session(mut engine: Engine) {
        engine.settings.learning = false;
        engine.settings.fuzzy = false;
        let mut mixed = engine.session(false).unwrap();
        for (raw, expected) in [
            ("jianchaRedisdehuancunpeizhi", "检查Redis的缓存配置"),
            ("yongPythondiaoyongGitHubAPI", "用Python调用GitHub API"),
            ("shiyongpythonkaifa", "使用Python开发"),
            ("jiancha'myVar'dezhi", "检查myVar的值"),
            ("jiancha'user_id'dezhi", "检查user_id的值"),
            ("jianchamaxRetryCount", "检查maxRetryCount"),
            ("jianchaHTTPClient", "检查HTTPClient"),
            ("zhegeuseStatezhuangtaimeiyougengxin","这个useState状态没有更新"),
            ("yongPythondiaoyongGitHubjiekou", "用Python调用GitHub接口"),
            ("woxiangyaoai", "我想要爱"),
        ] {
            for c in raw.chars() { mixed.input(Key::Char(c)); }
            assert_eq!(mixed.frame.choices.first().map(String::as_str), Some(expected), "{raw}: {:?}", mixed.frame.choices);
            mixed.input(Key::Back);
            mixed.input(Key::Char(raw.chars().last().unwrap()));
            assert_eq!(mixed.input(Key::Space).commit, expected);
            for c in raw.chars() { mixed.input(Key::Char(c)); }
            assert_eq!(mixed.input(Key::Enter).commit, raw);
        }
        for c in "shiyongpythonkaifa".chars() { mixed.input(Key::Char(c)); }
        assert_eq!(mixed.input(Key::Char('2')).commit, "适用Python开发");
        for c in "jianchaGitHubjiekou".chars() {mixed.input(Key::Char(c));}
        let page=mixed.frame.choices.clone();
        assert_eq!(page[1],"检查GitHub借口");
        assert_eq!(mixed.input(Key::Next).page,1);
        assert_eq!(mixed.input(Key::Prev).choices,page);
        assert_eq!(mixed.input(Key::Pick(1)).commit,"检查GitHub借口");
        for c in "jiancha'user_id'dezhi".chars() {mixed.input(Key::Char(c));}
        assert_eq!(mixed.input(Key::Char('1')).commit,"检查user_id的值");
        for raw in ["jianchaGitHubjiekou","jiancha'user_id'jiekou"] {
            for c in raw.chars(){mixed.input(Key::Char(c));}
            let orig=mixed.frame.clone();
            assert!(orig.mixed_edit);
            let first=mixed.input(Key::NextTab);
            assert_eq!(first.choices[0],"检查");
            assert!(first.commit.is_empty());
            assert!(mixed.input(Key::Next).page>0);
            assert_eq!(mixed.input(Key::Prev).choices,first.choices);
            let second=mixed.input(Key::Space);
            assert!(second.commit.is_empty());
            assert_eq!(mixed.input(Key::Back).choices,first.choices);
            assert_eq!(mixed.input(Key::Esc).choices,orig.choices);
            mixed.input(Key::NextTab);
            mixed.input(Key::Space);
            let mut other=engine.session(false).unwrap();
            for c in "yongPythonkaifa".chars(){other.input(Key::Char(c));}
            let i=second.choices.iter().position(|s|s=="接口").unwrap();
            let done=mixed.input(Key::Pick(i));
            assert_eq!(done.commit,if raw.contains('_'){"检查user_id接口"}else{"检查GitHub接口"});
            assert!(done.preedit.is_empty());
            for c in raw.chars(){mixed.input(Key::Char(c));}
            mixed.input(Key::NextTab);
            mixed.input(Key::Space);
            assert_eq!(mixed.input(Key::Enter).commit,raw);
        }

        // Verify page_size 5, 8, 9 (including page_size == Rime menu size 9)
        for &ps in &[5usize, 8, 9] {
            engine.settings.page = ps;
            let mut s = engine.session(false).unwrap();
            for c in "shi".chars() { s.input(Key::Char(c)); }
            assert_eq!(s.frame.choices.len(), ps);
            assert!(s.frame.more, "expected more=true for 'shi' at page_size={ps}");

            // Same-page Down / Up / Prev must preserve choices & update selected cleanly
            let choices0 = s.frame.choices.clone();
            let f1 = s.input(Key::Down);
            assert_eq!(f1.selected, 1);
            assert_eq!(f1.choices, choices0);
            assert_eq!(f1.page, 0);
            assert!(f1.eaten);
            let f0 = s.input(Key::Prev);
            assert_eq!(f0.selected, 0);
            assert_eq!(f0.choices, choices0);
            let f_up = s.input(Key::Up);
            assert_eq!(f_up.selected, 0);
            assert_eq!(f_up.choices, choices0);

            // Page turn forward and back
            let p1 = s.input(Key::Next);
            assert_eq!(p1.page, 1);
            assert!(!p1.choices.is_empty());
            let back = s.input(Key::Up);
            assert_eq!(back.page, 0);
            assert_eq!(back.selected, ps - 1);
            assert_eq!(back.choices, choices0);
            s.input(Key::Esc);
        }

        // Verify fuzzy incremental exact_rank matches typing, BackSpace, and reset
        engine.settings.fuzzy = true;
        engine.settings.fuzzy_retroflex = true;
        engine.settings.fuzzy_nasals = true;
        engine.settings.fuzzy_n_l = true;
        engine.settings.page = 8;
        let mut s = engine.session(false).unwrap();
        for c in "zhongguo".chars() { s.input(Key::Char(c)); }
        assert_eq!(s.frame.choices.first().map(String::as_str), Some("中国"));
        s.input(Key::Back);
        s.input(Key::Char('o'));
        assert_eq!(s.frame.choices.first().map(String::as_str), Some("中国"));
        let committed = s.input(Key::Space);
        assert_eq!(committed.commit, "中国");
        assert!(s.exact_raw.is_empty());

        // Emoji integration: trigger, Numpad(':') bypass, 12:30 digit bypass, and emoji_picker=false
        engine.settings.emoji_picker = true;
        let mut s = engine.session(false).unwrap();
        let f = s.input(Key::Numpad(':'));
        assert_eq!(f.commit, ":");
        assert!(!f.emoji);
        assert!(s.emoji_panel().is_none());

        s.input(Key::Char('2'));
        let f = s.input(Key::Char(':'));
        assert_eq!(f.commit, ":");
        assert!(!f.emoji);

        let f = s.input(Key::Char(':'));
        assert!(f.emoji);
        assert_eq!(f.preedit, ":");
        assert!(s.emoji_panel().is_some());
        let f = s.input(Key::Char(':'));
        assert!(!f.emoji);
        assert_eq!(f.commit, "：");
        assert!(s.emoji_panel().is_none());

        engine.settings.emoji_picker = false;
        let mut s_off = engine.session(false).unwrap();
        let f = s_off.input(Key::Char(':'));
        assert!(!f.emoji);
        assert_eq!(f.commit, "：");
        assert!(s_off.emoji_panel().is_none());

        // M1 Literal protection integration checks
        engine.settings.emoji_picker = true;
        engine.settings.literal_protection = true;
        engine.settings.fuzzy = false;
        engine.settings.page = 5;
        let mut s = engine.session(false).unwrap();

        let type_all = |sess: &mut Session, text: &str, end_key: Option<Key>| -> String {
            sess.reset(false);
            let mut out = String::new();
            for c in text.chars() {
                let f = sess.input(Key::Char(c));
                if !f.commit.is_empty() {
                    out.push_str(&f.commit);
                } else if !f.eaten {
                    out.push(c);
                }
            }
            if let Some(k) = end_key {
                let f = sess.input(k);
                assert!(f.eaten, "terminal key must be eaten to avoid accidental command execution");
                if !f.commit.is_empty() {
                    out.push_str(&f.commit);
                }
            }
            out
        };

        // 1. Explicit URL, drive path, localhost:port, IP:port + path
        assert_eq!(
            type_all(&mut s, "https://example.com/api/v1?a=1&b=2#top", Some(Key::Enter)),
            "https://example.com/api/v1?a=1&b=2#top"
        );
        assert_eq!(
            type_all(&mut s, "www.github.com/rust-lang/rust", Some(Key::Space)),
            "www.github.com/rust-lang/rust"
        );
        assert_eq!(
            type_all(&mut s, r"C:\Users\dev\app_v2.rs", Some(Key::Enter)),
            r"C:\Users\dev\app_v2.rs"
        );
        assert_eq!(
            type_all(&mut s, "D:/work/docs/plan.md", Some(Key::Space)),
            "D:/work/docs/plan.md"
        );
        assert_eq!(
            type_all(&mut s, "localhost:3000/health", Some(Key::Enter)),
            "localhost:3000/health"
        );
        assert_eq!(
            type_all(&mut s, "127.0.0.1:8080", None),
            "127.0.0.1:8080"
        );
        assert_eq!(
            type_all(&mut s, "127.0.0.1:8080/api/v1/status", Some(Key::Enter)),
            "127.0.0.1:8080/api/v1/status"
        );

        // 2. Backspace reverts literal recognition back to Rime composition
        s.reset(false);
        for c in "https:".chars() { s.input(Key::Char(c)); }
        assert_eq!(s.frame.preedit, "https:");
        s.input(Key::Back);
        assert_eq!(s.raw(), "https");
        assert!(s.literal.is_none());
        s.input(Key::Esc);

        for c in r"C:\".chars() { s.input(Key::Char(c)); }
        assert_eq!(s.frame.preedit, r"C:\");
        s.input(Key::Back);
        assert_eq!(s.frame.preedit, "C:");
        s.input(Key::Back);
        assert_eq!(s.raw(), "C");
        assert!(s.literal.is_none());
        s.input(Key::Esc);

        for c in "user_".chars() { s.input(Key::Char(c)); }
        assert_eq!(s.frame.preedit, "user_");
        s.input(Key::Back);
        assert_eq!(s.raw(), "user");
        assert!(s.literal.is_none());
        s.input(Key::Esc);

        // 3. Ambiguous commands & variables provide literal candidate while keeping Chinese & Enter raw
        for c in "useState".chars() { s.input(Key::Char(c)); }
        assert_eq!(s.frame.choices.first().map(String::as_str), Some("useState"));
        assert_eq!(s.input(Key::Space).commit, "useState");

        for c in "fooBar".chars() { s.input(Key::Char(c)); }
        assert_eq!(s.frame.choices.first().map(String::as_str), Some("fooBar"));
        assert!(s.frame.choices.len() > 1, "Chinese candidate should remain selectable");
        assert_eq!(s.input(Key::Enter).commit, "fooBar");

        for c in "ts".chars() { s.input(Key::Char(c)); }
        assert_ne!(s.frame.choices.first().map(String::as_str), Some("ts"), "must not steal Chinese top choice");
        let ts_idx = s.frame.choices.iter().position(|c| c == "ts").expect("ts literal candidate");
        assert_eq!(s.input(Key::Pick(ts_idx)).commit, "ts");

        // 4. Chinese sentence-ending punctuation, time, decimal, emoji, and partial selection priority
        assert_eq!(type_all(&mut s, "nihao.", None), "你好。");
        assert_eq!(type_all(&mut s, "12:30", None), "12:30");
        assert_eq!(type_all(&mut s, "3.14", None), "3.14");
        assert_eq!(type_all(&mut s, "user_id.", None), "user_id。");

        // Partial selection priority: once Chinese prefix is picked, ':' must NOT enter literal mode.
        s.reset(false);
        for c in "woc".chars() { s.input(Key::Char(c)); }
        // Pick first single-char/prefix candidate if partial, or verify preedit non-ASCII skips literal.
        s.input(Key::Esc);
        for c in "woshic".chars() { s.input(Key::Char(c)); }
        s.input(Key::Pick(1)); // partial selection leaves remaining ascii with Chinese prefix
        if !s.frame.preedit.is_empty() && !s.frame.preedit.is_ascii() {
            let f = s.input(Key::Char(':'));
            assert!(s.literal.is_none());
            assert!(f.commit.ends_with('：'));
        } else {
            s.input(Key::Esc);
        }

        // Emoji ':' still works cleanly when idle and not preceded by a digit
        s.reset(false);
        let f = s.input(Key::Char(':'));
        assert!(f.emoji);
        s.input(Key::Esc);

        // Turning off literal_protection restores legacy punctuation behavior
        engine.settings.literal_protection = false;
        let mut s_legacy = engine.session(false).unwrap();
        for c in "https".chars() { s_legacy.input(Key::Char(c)); }
        let f = s_legacy.input(Key::Char(':'));
        assert!(f.commit.ends_with('：'));
        assert!(f.preedit.is_empty());

        // M3.1 Domain Packs integration checks (enable / mixed / secondary safety / disable rollback)
        engine.settings.literal_protection = true;
        engine.settings.mixed_learning = false;
        reload_mixed_learning(false);
        engine.settings.domain_packs = DomainPacks::default();
        let baseline_of = |eng: &Engine, raw: &str| -> Vec<String> {
            let mut s = eng.session(false).unwrap();
            for c in raw.chars() { s.input(Key::Char(c)); }
            let out = s.frame.choices.clone();
            s.input(Key::Esc);
            out
        };
        let deepseek_base = baseline_of(&engine, "deepseek");
        let nextjs_base = baseline_of(&engine, "nextjs");
        let fastapi_base = baseline_of(&engine, "fastapi");
        let clickhouse_base = baseline_of(&engine, "clickhouse");
        let kubectl_base = baseline_of(&engine, "kubectl");

        engine.settings.domain_packs = DomainPacks::all();
        assert_eq!(baseline_of(&engine, "deepseek").first().map(String::as_str), Some("DeepSeek"));
        assert_eq!(baseline_of(&engine, "nextjs").first().map(String::as_str), Some("Next.js"));
        assert_eq!(baseline_of(&engine, "fastapi").first().map(String::as_str), Some("FastAPI"));
        assert_eq!(baseline_of(&engine, "clickhouse").first().map(String::as_str), Some("ClickHouse"));
        assert_eq!(baseline_of(&engine, "kubectl").first().map(String::as_str), Some("kubectl"));
        assert_eq!(
            baseline_of(&engine, "yongnextjskaifa").first().map(String::as_str),
            Some("用Next.js开发")
        );
        // Secondary abbreviations must never steal Chinese top choice
        let mut s_sec = engine.session(false).unwrap();
        for c in "rag".chars() { s_sec.input(Key::Char(c)); }
        assert!(s_sec.frame.choices.iter().any(|c| c == "RAG"));
        s_sec.input(Key::Esc);

        // Disabling all packs restores exact baseline ranking
        engine.settings.domain_packs = DomainPacks::default();
        assert_eq!(baseline_of(&engine, "deepseek"), deepseek_base);
        assert_eq!(baseline_of(&engine, "nextjs"), nextjs_base);
        assert_eq!(baseline_of(&engine, "fastapi"), fastapi_base);
        assert_eq!(baseline_of(&engine, "clickhouse"), clickhouse_base);
        assert_eq!(baseline_of(&engine, "kubectl"), kubectl_base);

        // M3.3 Mixed-input & casing local learning integration checks
        let phrases_file = home().join("phrases.tsv");
        fs::write(&phrases_file, "dz\t测试地址\r\n").unwrap();
        let phrases_before = fs::read(&phrases_file).unwrap();

        engine.settings.mixed_learning = true;
        engine.settings.domain_packs = DomainPacks::default();
        reload_mixed_learning(true);
        let mut s_learn = engine.session(false).unwrap();

        // Confirm custom-cased ASCII identifier with Enter -> learned & boosted
        for c in "MyCustomVar".chars() { s_learn.input(Key::Char(c)); }
        assert_eq!(s_learn.input(Key::Enter).commit, "MyCustomVar");
        // Confirm mixed composition via Tab segment edit -> learned & boosted
        for c in "jianchaGitHubjiekou".chars() { s_learn.input(Key::Char(c)); }
        assert_eq!(s_learn.input(Key::Space).commit, "检查GitHub接口");
        // Esc-canceled input and URL/path must NOT be learned
        for c in "EscOnlyVar".chars() { s_learn.input(Key::Char(c)); }
        s_learn.input(Key::Esc);
        type_all(&mut s_learn, "https://example.com/no-learn", Some(Key::Enter));
        type_all(&mut s_learn, r"C:\Users\dev\no_learn.rs", Some(Key::Enter));
        flush_mixed_learning();

        // Simulate full restart via reload from disk
        reload_mixed_learning(true);
        let entries = load_mixed_learning_from(&mixed_learning_path());
        assert!(entries.iter().any(|e| e.key == "mycustomvar" && e.text == "MyCustomVar"));
        assert!(entries.iter().any(|e| e.key == "jianchagithubjiekou" && e.text == "检查GitHub接口"));
        assert!(!entries.iter().any(|e| e.key == "esconlyvar"));
        assert!(!entries.iter().any(|e| e.text.contains("http") || e.text.contains("C:\\")));

        // Lowercase lookup now surfaces boosted casing at position 0
        let mut s_restarted = engine.session(false).unwrap();
        for c in "mycustomvar".chars() { s_restarted.input(Key::Char(c)); }
        assert_eq!(s_restarted.frame.choices.first().map(String::as_str), Some("MyCustomVar"));
        s_restarted.input(Key::Esc);

        // Disabling mixed_learning stops both boosting and recording new items
        engine.settings.mixed_learning = false;
        reload_mixed_learning(false);
        let mut s_off_ml = engine.session(false).unwrap();
        for c in "mycustomvar".chars() { s_off_ml.input(Key::Char(c)); }
        assert_ne!(s_off_ml.frame.choices.first().map(String::as_str), Some("MyCustomVar"));
        s_off_ml.input(Key::Esc);
        for c in "IgnoredVar".chars() { s_off_ml.input(Key::Char(c)); }
        assert_eq!(s_off_ml.input(Key::Enter).commit, "IgnoredVar");
        flush_mixed_learning();
        let entries_after_off = load_mixed_learning_from(&mixed_learning_path());
        assert!(!entries_after_off.iter().any(|e| e.key == "ignoredvar"));

        // Deleting an entry removes boosting after reload
        assert!(delete_mixed_learning_at(&mixed_learning_path(), "mycustomvar", "MyCustomVar").unwrap());
        engine.settings.mixed_learning = true;
        reload_mixed_learning(true);
        let mut s_deleted = engine.session(false).unwrap();
        for c in "mycustomvar".chars() { s_deleted.input(Key::Char(c)); }
        assert_ne!(s_deleted.frame.choices.first().map(String::as_str), Some("MyCustomVar"));
        s_deleted.input(Key::Esc);

        // Existing custom phrases file must stay byte-identical
        assert_eq!(fs::read(&phrases_file).unwrap(), phrases_before);

        // M3.2 Multi-line templates, variables, lazy clipboard, and safe slash triggering
        let tpl_phrases = [
            "addr\tml:收件人：张三\\n地址：上海市",
            "/bug\tml:问题：{{cursor}}\\n日期：{{date}}\\n时间：{{datetime}}",
            "/clip\tml:引用：\\n{{clipboard}}\\n结束",
            "/static\tml:第一行\\n第二行",
            "/help2\t自定义帮助说明",
        ].join("\r\n");
        let tpl_index = WordIndex::build(&tpl_phrases, Vec::new());
        let mut tpl_settings = engine.settings.clone();
        tpl_settings.slash_templates = true;
        tpl_settings.mixed_learning = true;
        let tpl_engine = engine.reconfigured(tpl_settings, Some(tpl_index));
        let fixed_now = TemplateNow { year: 2026, month: 12, day: 21, hour: 14, minute: 30 };
        let mut s_tpl = tpl_engine.session(false).unwrap();
        let clip_calls = std::cell::Cell::new(0usize);

        // 1. Plain alphabetic multi-line phrase: single-line preview, full commit on Space
        for c in "addr".chars() { s_tpl.input_with_env(Key::Char(c), fixed_now, || None); }
        let addr_prev = s_tpl.frame.choices[0].clone();
        assert!(addr_prev.contains('↵') && !addr_prev.contains('\n'), "unexpected preview: {addr_prev}");
        let addr_done = s_tpl.input_with_env(Key::Space, fixed_now, || { clip_calls.set(clip_calls.get() + 1); Some("NO".into()) });
        assert_eq!(addr_done.commit, "收件人：张三\n地址：上海市");
        assert_eq!(addr_done.commit_caret, None);
        assert_eq!(clip_calls.get(), 0);

        // 2. Slash template preview, {{date}}/{{datetime}}/{{cursor}} expansion, Enter literal, Esc cancel
        for c in "/bug".chars() {
            s_tpl.input_with_env(Key::Char(c), fixed_now, || { clip_calls.set(clip_calls.get() + 1); Some("NO".into()) });
        }
        assert_eq!(s_tpl.frame.choices.len(), 1);
        assert!(s_tpl.frame.choices[0].contains("/bug · 问题：│ ↵ 日期：2026-12-21"));
        assert_eq!(clip_calls.get(), 0);
        // Enter MUST commit literal /bug without expanding
        assert_eq!(s_tpl.input_with_env(Key::Enter, fixed_now, || None).commit, "/bug");
        // Esc cancels
        for c in "/bug".chars() { s_tpl.input_with_env(Key::Char(c), fixed_now, || None); }
        assert!(s_tpl.input_with_env(Key::Esc, fixed_now, || None).commit.is_empty());
        // Space confirms expansion with exact UTF-16 caret position
        for c in "/bug".chars() { s_tpl.input_with_env(Key::Char(c), fixed_now, || None); }
        let bug_done = s_tpl.input_with_env(Key::Space, fixed_now, || { clip_calls.set(clip_calls.get() + 1); Some("NO".into()) });
        assert_eq!(bug_done.commit, "问题：\n日期：2026-12-21\n时间：2026-12-21 14:30");
        assert_eq!(bug_done.commit_caret, Some("问题：".encode_utf16().count() as i32));
        assert_eq!(clip_calls.get(), 0);

        // 3. Explicit clipboard variable: NEVER read during preview, read ONLY on confirm
        for c in "/clip".chars() {
            s_tpl.input_with_env(Key::Char(c), fixed_now, || { clip_calls.set(clip_calls.get() + 1); Some("CLIP_DATA".into()) });
        }
        assert!(s_tpl.frame.choices[0].contains("[剪贴板]"));
        assert_eq!(clip_calls.get(), 0, "clipboard must not be read while previewing");
        let clip_done = s_tpl.input_with_env(Key::Space, fixed_now, || { clip_calls.set(clip_calls.get() + 1); Some("CLIP_DATA".into()) });
        assert_eq!(clip_calls.get(), 1);
        assert_eq!(clip_done.commit, "引用：\nCLIP_DATA\n结束");

        // 4. Bare '/' + Space commits '/ ', '//' commits '//', unknown '/help' hides popup & passes through
        s_tpl.input_with_env(Key::Char('/'), fixed_now, || None);
        assert_eq!(s_tpl.input_with_env(Key::Space, fixed_now, || None).commit, "/ ");
        s_tpl.input_with_env(Key::Char('/'), fixed_now, || None);
        assert_eq!(s_tpl.input_with_env(Key::Char('/'), fixed_now, || None).commit, "//");
        for c in "/help".chars() { s_tpl.input_with_env(Key::Char(c), fixed_now, || None); }
        // '/help2' matches prefix; '/helpx' has zero matches
        s_tpl.input_with_env(Key::Char('x'), fixed_now, || None);
        assert!(s_tpl.frame.choices.is_empty());
        assert_eq!(s_tpl.input_with_env(Key::Space, fixed_now, || None).commit, "/helpx ");

        // 5. Path context '/usr/local/bin' enters literal path protection and never expands
        assert_eq!(type_all(&mut s_tpl, "/usr/local/bin", Some(Key::Enter)), "/usr/local/bin");
        assert_eq!(s_tpl.input_with_env(Key::PathSlash, fixed_now, || None).commit, "/");

        // 6. Terminal apps suppress slash template triggering completely
        s_tpl.set_app_context(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
        assert!(s_tpl.in_terminal());
        let term_f = s_tpl.input_with_env(Key::Char('/'), fixed_now, || None);
        assert_eq!(term_f.commit, "/");
        assert!(term_f.preedit.is_empty());
        s_tpl.set_app_context(r"C:\Program Files\WindowsApps\Microsoft.WindowsTerminal\WindowsTerminal.exe");
        assert_eq!(s_tpl.input_with_env(Key::Char('/'), fixed_now, || None).commit, "/");
        s_tpl.set_app_context(r"C:\Windows\notepad.exe");
        assert!(!s_tpl.in_terminal());

        // 7. Turning slash_templates OFF disables '/' trigger
        let mut off_settings = tpl_engine.settings.clone();
        off_settings.slash_templates = false;
        let off_engine = tpl_engine.reconfigured(off_settings, None);
        let mut s_no_slash = off_engine.session(false).unwrap();
        let off_f = s_no_slash.input_with_env(Key::Char('/'), fixed_now, || None);
        assert_eq!(off_f.commit, "/");
        assert!(off_f.preedit.is_empty());

        // 8. Template confirmations must NOT pollute mixed_learning
        flush_mixed_learning();
        let learned_after_tpl = load_mixed_learning_from(&mixed_learning_path());
        assert!(!learned_after_tpl.iter().any(|e| e.key.contains("bug") || e.key.contains("addr") || e.text.contains("CLIP_DATA")));
    }
}


