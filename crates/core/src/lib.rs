use serde::{Deserialize, Serialize};
use std::{path::PathBuf,fs,io};
pub mod app_rules;
pub mod dictionaries;
pub mod ipc;mod peer;
pub mod mixed_learning;
pub mod packs;
pub mod templates;
pub use app_rules::{
    AppLanguageMode, AppLanguageRule, AppModeTracker, app_basename, effective_app_mode,
    match_app_rule, normalize_app_key, sanitize_app_rules,
};
pub use mixed_learning::{
    MixedLearningEntry, clear_mixed_learning_at, delete_mixed_learning_at,
    export_mixed_learning_tsv, is_learnable_confirmation, load_mixed_learning_from,
    mixed_learning_path, normalize_learning_key, save_mixed_learning_to,
};
pub use packs::{
    DomainPacks, PackId, PackInfo, PackPriority, PackTerm, all_pack_infos, lookup_pack_term,
};
pub use templates::{
    ExpandedTemplate, MAX_CLIPBOARD_BYTES, MAX_PHRASE_BYTES, TemplateNow, decode_phrase_body,
    encode_phrase_body, expand_template_with, has_template_features, is_slash_code,
    is_terminal_app, is_valid_phrase_code, normalize_template_body, parse_phrase_entry,
    preview_template, read_system_clipboard, uses_clipboard,
};

pub fn parse_phrase(line: &str) -> Option<(&str, &str)> {
    let (code, text) = line.trim_start_matches('\u{feff}').trim().split_once(char::is_whitespace)?;
    let text = text.trim();
    (code.len() <= 180 && code.bytes().all(|b| b.is_ascii_alphabetic())
        && !text.is_empty() && text.len() < 512).then_some((code, text))
}

pub fn home() -> PathBuf {
    std::env::var_os("SUYAN_HOME").map(PathBuf::from).unwrap_or_else(||
        PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("SuyanIME"))
}
pub fn beside(file:&str)->PathBuf {std::env::current_exe().unwrap_or_default().with_file_name(file)}
#[derive(Clone, Debug, Default, Serialize,Deserialize,PartialEq,Eq)]
pub enum Theme {#[default] System,Light,Dark}
#[derive(Clone, Debug, Serialize,Deserialize)]
#[serde(default)]
pub struct Settings {
    pub remember: bool, pub chinese_punctuation:bool,pub fuzzy:bool, pub learning:bool,
    pub page:usize,pub font:u8,pub theme:Theme,
    pub fuzzy_retroflex:bool, pub fuzzy_nasals:bool, pub fuzzy_n_l:bool,
    pub emoji_picker: bool, pub emoji_history: bool,
    pub literal_protection: bool,
    pub app_rules: Vec<AppLanguageRule>,
    pub domain_packs: DomainPacks,
    pub mixed_learning: bool,
    pub slash_templates: bool,
}
impl Default for Settings {
    fn default()->Self{Self{remember:true,chinese_punctuation:true,fuzzy:false,learning:true,page:5,font:16,theme:Theme::System,
        fuzzy_retroflex:true, fuzzy_nasals:true, fuzzy_n_l:true, emoji_picker: true, emoji_history: true,
        literal_protection: true, app_rules: Vec::new(), domain_packs: DomainPacks::default(),
        mixed_learning: true, slash_templates: true}}
}
impl Settings {
    // Old settings with just fuzzy=true enable all three groups.
    pub fn fuzzy_mask(&self) -> u8 {
        if !self.fuzzy { return 0; }
        u8::from(self.fuzzy_retroflex) | (u8::from(self.fuzzy_nasals)<<1) | (u8::from(self.fuzzy_n_l)<<2)
    }
    pub fn load()->Self {
        let mut r:Self=fs::read_to_string(home().join("settings.toml")).ok().and_then(|s|Self::from_toml_str(&s).ok()).unwrap_or_default();
        r.font=r.font.clamp(14,22);r.page=r.page.clamp(5,9);r.app_rules=sanitize_app_rules(r.app_rules);r
    }
    pub fn from_toml_str(s: &str) -> Result<Self, toml::de::Error> {
        let mut r: Self = toml::from_str(s)?;
        r.font = r.font.clamp(14, 22);
        r.page = r.page.clamp(5, 9);
        r.app_rules = sanitize_app_rules(r.app_rules);
        Ok(r)
    }
    pub fn to_toml_string(&self) -> Result<String, toml::ser::Error> {
        toml::to_string(self)
    }
    pub fn save(&self)->io::Result<()>{
        fs::create_dir_all(home())?;
        fs::write(home().join("settings.tmp"),self.to_toml_string().map_err(io::Error::other)?)?;
        fs::rename(home().join("settings.tmp"),home().join("settings.toml"))
    }
}
#[derive(Clone,Debug,Default,Serialize,Deserialize)]
pub struct Frame {
    pub eaten:bool,pub commit:String,pub preedit:String,pub caret:i32,
    pub choices:Vec<String>,pub selected:usize,pub page:usize,pub more:bool,pub english:bool,
    #[serde(default)] pub wide:bool,
    #[serde(default)] pub emoji: bool,
    #[serde(default,skip_serializing_if="std::ops::Not::not")] pub mixed_edit: bool,
    #[serde(default,skip_serializing_if="Option::is_none")] pub commit_caret: Option<i32>,
    pub serial:u32
}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub enum Key {
    Char(char),Back,Delete,Enter,Space,Esc,Left,Right,Home,End,Up,Down,Next,Prev,Pick(usize),
    Shift,Width,Punctuation,
    // Literal half-width numeric separator or keypad arithmetic operator.
    Numpad(char),
    // Idle slash immediately following an IPv4 address or IPv4:port in the host editor.
    LiteralSlash,
    // Idle slash immediately following an ASCII path/identifier character in the host editor.
    PathSlash,
    PickEmoji(u16),
    EmojiTab(u8),
    NextTab,
    PrevTab,
}
#[derive(Clone,Copy,Default,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub struct Anchor {pub owner:i64,pub sink:i64,pub left:i32,pub top:i32,pub bottom:i32}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub enum Action {
    Focus(String),FocusControl(String),Input(Key),Show(Anchor),Hide,Blur,BlurControl,Reload,ReloadSettings,Ping,Shutdown
}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct Request{pub session:u64,pub serial:u32,pub action:Action}
pub const CLICK:u32=0x8000+0x521;
pub const PICK_EMOJI: u32 = CLICK + 1;
pub const EMOJI_CMD: u32 = CLICK + 2;

pub const EMOJI_COLS: usize = 8;
pub const EMOJI_ROWS: usize = 5;
pub const EMOJI_PAGE_SIZE: usize = EMOJI_COLS * EMOJI_ROWS;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmojiCell {
    pub id: u16,
    pub glyph: &'static str,
    pub shortcode: &'static str,
    pub name: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmojiPanel {
    pub query: String,
    pub category: usize,
    pub categories: &'static [&'static str],
    pub page: usize,
    pub total_pages: usize,
    pub total_matches: usize,
    pub selected: usize,
    pub items: Vec<EmojiCell>,
}

pub fn load_emoji_mru_from(path: &std::path::Path) -> Vec<String> {
    fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save_emoji_mru_to(path: &std::path::Path, items: &[String]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    let bytes = serde_json::to_vec(items).map_err(io::Error::other)?;
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}

pub fn load_emoji_mru() -> Vec<String> {
    load_emoji_mru_from(&home().join("emoji_mru.json"))
}

pub fn save_emoji_mru(items: &[String]) -> io::Result<()> {
    save_emoji_mru_to(&home().join("emoji_mru.json"), items)
}

// Keep the clear request until the engine has discarded any pending in-memory
// edits. A stopped broker will consume it at startup before reading history.
pub fn request_emoji_clear(path: &std::path::Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path.with_extension("clear"), [])?;
    clear_emoji_files(path)
}

pub fn clear_emoji_files(path: &std::path::Path) -> io::Result<()> {
    for p in [path.to_owned(), path.with_extension("tmp")] {
        match fs::remove_file(p) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

pub fn is_ipv4_or_port(s: &str) -> bool {
    let (host, port) = match s.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (s, None),
    };
    if let Some(p) = port {
        if p.is_empty() || p.len() > 5 || !p.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        let Ok(num) = p.parse::<u32>() else { return false };
        if num == 0 || num > 65535 {
            return false;
        }
    }
    let mut parts = host.split('.');
    let mut count = 0usize;
    for part in &mut parts {
        count += 1;
        if count > 4 || part.is_empty() || part.len() > 3 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        if part.parse::<u8>().is_err() {
            return false;
        }
    }
    count == 4
}

pub fn ends_with_ipv4_or_port(s: &str) -> bool {
    let bytes = s.as_bytes();
    let mut start = bytes.len();
    while start > 0 && matches!(bytes[start - 1], b'0'..=b'9' | b'.' | b':') {
        start -= 1;
    }
    if start > 0 && bytes[start - 1].is_ascii_alphabetic() {
        return false;
    }
    is_ipv4_or_port(&s[start..])
}

#[derive(Default)]
pub struct ShiftTap(bool);
impl ShiftTap {
    pub fn down(&mut self, shift:bool, other:bool, repeat:bool) {
        if !shift || other {self.0=false;} else if !repeat {self.0=true;}
    }
    pub fn release(&mut self)->bool{std::mem::take(&mut self.0)}
    pub fn pending(&self)->bool{self.0}
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn shifted_shortcut_is_not_a_tap(){
        let mut tap=ShiftTap::default();
        tap.down(true,false,false);tap.down(false,true,false);tap.down(true,false,true);
        assert!(!tap.release());tap.down(true,true,false);assert!(!tap.release());
        tap.down(true,false,false);assert!(tap.release());assert!(!tap.release());
    }
    #[test] fn emoji_settings_and_frame_defaults(){
        let s: Settings = toml::from_str("").unwrap();
        assert!(s.emoji_picker && s.emoji_history && s.literal_protection && s.app_rules.is_empty());
        let private: Settings = toml::from_str("emoji_history = false").unwrap();
        assert!(!private.emoji_history && private.emoji_picker && private.learning && private.literal_protection);
        let s_off: Settings = toml::from_str("emoji_picker = false\nliteral_protection = false\n").unwrap();
        assert!(!s_off.emoji_picker && !s_off.literal_protection);
        let f: Frame = serde_json::from_str(r#"{"eaten":true,"commit":"","preedit":":","caret":1,"choices":[],"selected":0,"page":0,"more":false,"english":false,"serial":1}"#).unwrap();
        assert!(!f.emoji);
        assert_eq!(f.commit_caret, None);
    }
    #[test] fn legacy_settings_upgrade_and_ipv4_detection() {
        let legacy: Settings = toml::from_str(
            "remember = true\nchinese_punctuation = true\nfuzzy = true\nlearning = false\npage = 7\nfont = 18\ntheme = \"Dark\"\n"
        ).unwrap();
        assert!(legacy.remember && legacy.chinese_punctuation && legacy.fuzzy && !legacy.learning);
        assert_eq!(legacy.page, 7);
        assert_eq!(legacy.font, 18);
        assert_eq!(legacy.theme, Theme::Dark);
        assert!(legacy.literal_protection);
        assert!(legacy.app_rules.is_empty());
        assert_eq!(legacy.domain_packs, DomainPacks::default());
        assert!(legacy.mixed_learning);
        assert!(legacy.slash_templates);

        assert!(is_ipv4_or_port("127.0.0.1"));
        assert!(is_ipv4_or_port("127.0.0.1:8080"));
        assert!(is_ipv4_or_port("0.0.0.0:3000"));
        assert!(ends_with_ipv4_or_port("访问127.0.0.1:8080"));
        assert!(!is_ipv4_or_port("999.0.0.1"));
        assert!(!is_ipv4_or_port("12:30"));
        assert!(!is_ipv4_or_port("3.14"));
        assert!(!is_ipv4_or_port("127.0.0.1:0"));
        assert!(!is_ipv4_or_port("127.0.0.1:70000"));
    }
}

