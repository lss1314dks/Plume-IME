use std::{ffi::{CStr,CString,c_char},collections::HashMap,fs,rc::Rc};
use suyan_core::*;
use anyhow::{Result,ensure};
mod emoji;
mod emoji_aliases;
pub use emoji::{configure_emoji_history, emoji_history_dirty, flush_emoji_history};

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
struct Runtime;
impl Drop for Runtime{fn drop(&mut self){unsafe{sy_stop()}}}
// Prepared without a Runtime or Rime handles, so indexing can run on a pipe
// worker. Sessions share the finished, immutable snapshot on the broker thread.
pub struct WordIndex(HashMap<String,Vec<String>>);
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
        let mut words = HashMap::new();
        for line in include_str!("../../../resources/technical.tsv").lines().chain(phrases.lines()) {
            if let Some((a, b)) = parse_phrase(line) {
                words.insert(a.to_string(), vec![b.to_string()]);
            }
        }
        // Explicit short codes take precedence. Deduplicate across sources without cloning every entry twice.
        let extra_entries: usize = sources.iter().map(|(_, s)| s.entries.len()).sum();
        words.reserve(extra_entries);
        for (_, source) in sources {
            for (key, value) in source.entries {
                let list = words.entry(key).or_default();
                if !list.iter().any(|existing| existing == &value) {
                    list.push(value);
                }
            }
        }
        Self(words)
    }
}

fn schema(cfg: &Settings) -> (u8, bool) {
    (cfg.fuzzy_mask(), cfg.learning)
}

fn session_changed(a: &Settings, b: &Settings) -> bool {
    schema(a) != schema(b) || a.page != b.page
        || a.chinese_punctuation != b.chinese_punctuation || a.emoji_picker != b.emoji_picker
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
        // Startup keeps healthy sources usable even if one source cannot be read.
        // Explicit reloads are strict and leave the active snapshot intact on error.
        let words = WordIndex::build(
            &fs::read_to_string(home().join("phrases.tsv")).unwrap_or_default(),
            dictionaries::load().unwrap_or_default(),
        );
        Ok(Self{rt:Rc::new(Runtime),settings,words:Rc::new(words)})
    }
    pub fn reload(&mut self) {
        if let Ok(words) = WordIndex::load() {
            *self = self.reconfigured(Settings::load(), Some(words));
            configure_emoji_history(self.settings.emoji_history);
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
            chinese:cfg.chinese_punctuation,emoji_enabled:cfg.emoji_picker,emoji:emoji::EmojiSession::default(),frame:Frame{english,..Default::default()},prefix:0,digit:false,quote:[false;2]})
    }
}
pub struct Session {
    _rt:Rc<Runtime>, id:usize, exact:usize, exact_raw:String, promoted:usize, page_size:usize, schema:(u8,bool), words:Rc<WordIndex>,
    punct_default:bool, english:bool,wide:bool,chinese:bool,emoji_enabled:bool,emoji:emoji::EmojiSession,prefix:usize,digit:bool,quote:[bool;2],pub frame:Frame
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
    pub fn reset(&mut self,english:bool){self.english=english;self.chinese=self.punct_default;self.wide=false;self.digit=false;self.quote=[false;2];self.emoji.close();self.frame=self.finish(String::new());}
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
        let raw_cow=unsafe{let p=sy_raw(self.id);if p.is_null(){std::borrow::Cow::Borrowed("")}else{CStr::from_ptr(p).to_string_lossy()}};
        if raw_cow.is_empty() && self.exact!=0 && !self.exact_raw.is_empty() {
            unsafe{sy_clear(self.exact);}
            self.exact_raw.clear();
        }
        let words=self.words.0.get(raw_cow.as_ref()).map(Vec::as_slice).unwrap_or_default();
        if page==0 {self.prefix=words.len();}
        let offset=page*self.page_size;
        let start=offset.saturating_sub(self.prefix);
        unsafe{sy_snapshot(self.id,start as i32,self.page_size as i32+1,std::ptr::from_mut(&mut f).cast(),receive)}
        if page==0 && self.prefix==1 && f.choices.first()==words.first(){
            self.prefix=0;
        }
        if offset<self.prefix {
            f.choices.splice(0..0,words[offset..].iter().take(self.page_size+1).cloned());
        }
        f.more=f.more || f.choices.len()>self.page_size;
        f.choices.truncate(self.page_size);
        self.promoted = if page==0 && self.exact!=0 {
            let raw_owned=raw_cow.into_owned();
            self.exact_rank(&raw_owned,&f)
        } else {0};
        if self.promoted>0 {f.choices[..=self.promoted].rotate_right(1);}
        f.selected=f.selected.min(f.choices.len().saturating_sub(1));
        f
    }
    fn choose(&mut self,k:usize)->Frame{
        if k>=self.frame.choices.len(){return self.frame.clone();}
        // Convert the visual position back to the engine index on every selection path.
        let original=if k==0 {self.promoted} else if k<=self.promoted {k-1} else {k};
        let pos=self.frame.page*self.page_size+original;
        if pos<self.prefix {return self.finish(self.frame.choices[k].clone());}
        unsafe{sy_pick(self.id,(pos-self.prefix) as i32);}
        self.snapshot(0,0)
    }
    fn finish(&mut self,text:String)->Frame{
        unsafe{
            sy_clear(self.id);
            if self.exact!=0 && !self.exact_raw.is_empty() {
                sy_clear(self.exact);
                self.exact_raw.clear();
            }
        }
        Frame{eaten:true,english:self.english,commit:text,..Default::default()}
    }
    fn punct(&mut self,c:char)->String{
        punct_char(self.chinese,self.wide,self.digit,&mut self.quote,c)
    }
    pub fn input(&mut self,key:Key)->Frame{
        use Key::*;
        self.frame.commit.clear();
        if self.emoji.is_active() {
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
        let active=!self.frame.preedit.is_empty();
        let (p,s)=(self.frame.page,self.frame.selected);
        let pass=||Frame::default();
        let f=match key{
            Shift=>{let raw=self.raw();self.english=!self.english;self.finish(raw)}
            _ if self.english=>pass(),
            Width|Punctuation=>{if matches!(key,Width){self.wide=!self.wide}else{self.chinese=!self.chinese} self.frame.clone()}
            Char(':') if !active && !self.digit && self.emoji_enabled => {
                self.emoji.open();
                self.emoji_frame()
            }
            Esc if active=>self.finish(String::new()),
            Enter if active=>self.finish(self.raw()),
            Space if active=>if self.frame.choices.is_empty(){self.finish(self.raw())}else{self.choose(s)},
            Space=>self.finish(if self.wide{"　"}else{" "}.into()),
            Pick(k) if active=>self.choose(k),
            Char('1'..='9') if active=>{let Char(c)=key else{unreachable!()};self.choose(c as usize-49)}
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
                    let selected=self.choose(s);text=selected.commit;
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
        let index = WordIndex::build("abc 短语", vec![source(), source()]);
        assert_eq!(index.0["abc"], ["短语", "额外"]);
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
    }
}


