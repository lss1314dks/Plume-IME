use serde::{Deserialize, Serialize};
use std::{path::PathBuf,fs,io};
pub mod dictionaries;
pub mod ipc;mod peer;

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
}
impl Default for Settings {
    fn default()->Self{Self{remember:true,chinese_punctuation:true,fuzzy:false,learning:true,page:5,font:16,theme:Theme::System,
        fuzzy_retroflex:true, fuzzy_nasals:true, fuzzy_n_l:true, emoji_picker: true, emoji_history: true}}
}
impl Settings {
    // Old settings with just fuzzy=true enable all three groups.
    pub fn fuzzy_mask(&self) -> u8 {
        if !self.fuzzy { return 0; }
        u8::from(self.fuzzy_retroflex) | (u8::from(self.fuzzy_nasals)<<1) | (u8::from(self.fuzzy_n_l)<<2)
    }
    pub fn load()->Self {
        let mut r:Self=fs::read_to_string(home().join("settings.toml")).ok().and_then(|s|toml::from_str(&s).ok()).unwrap_or_default();
        r.font=r.font.clamp(14,22);r.page=r.page.clamp(5,9);r
    }
    pub fn save(&self)->io::Result<()>{
        fs::create_dir_all(home())?;
        fs::write(home().join("settings.tmp"),toml::to_string(self).map_err(io::Error::other)?)?;
        fs::rename(home().join("settings.tmp"),home().join("settings.toml"))
    }
}
#[derive(Clone,Debug,Default,Serialize,Deserialize)]
pub struct Frame {
    pub eaten:bool,pub commit:String,pub preedit:String,pub caret:i32,
    pub choices:Vec<String>,pub selected:usize,pub page:usize,pub more:bool,pub english:bool,
    #[serde(default)] pub wide:bool,
    #[serde(default)] pub emoji: bool,
    pub serial:u32
}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub enum Key {
    Char(char),Back,Delete,Enter,Space,Esc,Left,Right,Home,End,Up,Down,Next,Prev,Pick(usize),
    Shift,Width,Punctuation,
    // Literal half-width numeric separator or keypad arithmetic operator.
    Numpad(char),
    PickEmoji(u16),
    EmojiTab(u8),
    NextTab,
    PrevTab,
}
#[derive(Clone,Copy,Default,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub struct Anchor {pub owner:i64,pub sink:i64,pub left:i32,pub top:i32,pub bottom:i32}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub enum Action {
    Focus(String),Input(Key),Show(Anchor),Hide,Blur,Reload,ReloadSettings,Ping,Shutdown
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
        assert!(s.emoji_picker && s.emoji_history);
        let private: Settings = toml::from_str("emoji_history = false").unwrap();
        assert!(!private.emoji_history && private.emoji_picker && private.learning);
        let s_off: Settings = toml::from_str("emoji_picker = false\n").unwrap();
        assert!(!s_off.emoji_picker);
        let f: Frame = serde_json::from_str(r#"{"eaten":true,"commit":"","preedit":":","caret":1,"choices":[],"selected":0,"page":0,"more":false,"english":false,"serial":1}"#).unwrap();
        assert!(!f.emoji);
    }
}

