use std::{
    collections::HashMap,
    path::PathBuf,
    cell::RefCell,
    sync::OnceLock,
};
use suyan_core::{EmojiCell, EmojiPanel, Key, EMOJI_COLS, EMOJI_PAGE_SIZE};
use crate::emoji_aliases::{ALIASES, POPULAR_GLYPHS};

pub const EMOJI_CATEGORIES: &[&str] = &[
    "常用", "表情", "人物", "自然", "食物", "旅行", "活动", "物品", "符号", "旗帜",
];
const MAX_MRU: usize = 32;
const MAX_QUERY_LEN: usize = 40;

struct EmojiEntry {
    id: u16,
    glyph: &'static str,
    shortcode: &'static str,
    shortcodes_start: u16,
    shortcodes_len: u8,
    name: &'static str,
    aliases_start: u16,
    aliases_len: u8,
}

struct EmojiCatalog {
    entries: Vec<EmojiEntry>,
    shortcode_pool: Vec<&'static str>,
    alias_pool: Vec<&'static str>,
    by_glyph: HashMap<&'static str, u16>,
    groups: [Vec<u16>; 10],
}

static CATALOG: OnceLock<EmojiCatalog> = OnceLock::new();
// Engine and all of its sessions are !Send and live on one broker thread.
// Keep their history shared without performing writes during key dispatch.
thread_local! {
    static HISTORY: RefCell<History> = RefCell::new(History::new(Some(
        suyan_core::home().join("emoji_mru.json")
    )));
}

pub fn configure_emoji_history(enabled: bool) {
    HISTORY.with_borrow_mut(|history| history.configure(enabled));
}

pub fn flush_emoji_history() {
    HISTORY.with_borrow_mut(History::flush);
}

pub fn emoji_history_dirty() -> bool {
    HISTORY.with_borrow(|history| history.dirty)
}

fn group_index(g: emojis::Group) -> usize {
    match g {
        emojis::Group::SmileysAndEmotion => 1,
        emojis::Group::PeopleAndBody => 2,
        emojis::Group::AnimalsAndNature => 3,
        emojis::Group::FoodAndDrink => 4,
        emojis::Group::TravelAndPlaces => 5,
        emojis::Group::Activities => 6,
        emojis::Group::Objects => 7,
        emojis::Group::Symbols => 8,
        emojis::Group::Flags => 9,
    }
}

fn catalog() -> &'static EmojiCatalog {
    CATALOG.get_or_init(|| {
        let mut entries = Vec::with_capacity(2048);
        let mut shortcode_pool = Vec::with_capacity(2560);
        let mut by_glyph = HashMap::with_capacity(2048);
        let mut groups: [Vec<u16>; 10] = std::array::from_fn(|_| Vec::new());

        for e in emojis::iter() {
            let glyph = e.as_str();
            if by_glyph.contains_key(glyph) {
                continue;
            }
            let Ok(id) = u16::try_from(entries.len()) else { break };
            let sc_start = shortcode_pool.len() as u16;
            shortcode_pool.extend(e.shortcodes());
            let sc_len = (shortcode_pool.len() - sc_start as usize).min(u8::MAX as usize) as u8;
            let shortcode = if sc_len > 0 { shortcode_pool[sc_start as usize] } else { "" };
            let name = e.name();
            let grp = group_index(e.group());
            entries.push(EmojiEntry {
                id,
                glyph,
                shortcode,
                shortcodes_start: sc_start,
                shortcodes_len: sc_len,
                name,
                aliases_start: 0,
                aliases_len: 0,
            });
            by_glyph.insert(glyph, id);
            groups[grp].push(id);
        }

        let mut alias_pairs: Vec<(u16, &'static str)> = Vec::with_capacity(ALIASES.len() * 3);
        for &(glyph, alias_list) in ALIASES {
            if let Some(id) = resolve_glyph(&by_glyph, glyph) {
                for &a in alias_list {
                    alias_pairs.push((id, a));
                }
            }
        }
        alias_pairs.sort_by_key(|&(id, _)| id);
        let mut alias_pool = Vec::with_capacity(alias_pairs.len());
        let mut i = 0;
        while i < alias_pairs.len() {
            let id = alias_pairs[i].0;
            let start = alias_pool.len() as u16;
            while i < alias_pairs.len() && alias_pairs[i].0 == id {
                let a = alias_pairs[i].1;
                if !alias_pool[start as usize..].contains(&a) {
                    alias_pool.push(a);
                }
                i += 1;
            }
            let len = (alias_pool.len() - start as usize).min(u8::MAX as usize) as u8;
            entries[id as usize].aliases_start = start;
            entries[id as usize].aliases_len = len;
        }

        let mut pop_seen = vec![false; entries.len()];
        for &glyph in POPULAR_GLYPHS {
            if let Some(id) = resolve_glyph(&by_glyph, glyph) && !pop_seen[id as usize] {
                pop_seen[id as usize] = true;
                groups[0].push(id);
            }
        }

        EmojiCatalog { entries, shortcode_pool, alias_pool, by_glyph, groups }
    })
}

fn resolve_glyph(by_glyph: &HashMap<&'static str, u16>, glyph: &str) -> Option<u16> {
    if let Some(&id) = by_glyph.get(glyph) {
        return Some(id);
    }
    emojis::get(glyph).and_then(|e| by_glyph.get(e.as_str()).copied())
}

#[inline]
fn ascii_starts_with_lower(haystack: &str, q_lower: &str) -> bool {
    let hb = haystack.as_bytes();
    let qb = q_lower.as_bytes();
    hb.len() >= qb.len() && hb[..qb.len()].iter().zip(qb).all(|(&h, &q)| h.to_ascii_lowercase() == q)
}

#[inline]
fn ascii_contains_lower(haystack: &str, q_lower: &str) -> bool {
    let hb = haystack.as_bytes();
    let qb = q_lower.as_bytes();
    if qb.is_empty() {
        return true;
    }
    if hb.len() < qb.len() {
        return false;
    }
    let first = qb[0];
    let limit = hb.len() - qb.len();
    let mut i = 0;
    while i <= limit {
        if hb[i].to_ascii_lowercase() == first
            && hb[i + 1..i + qb.len()].iter().zip(&qb[1..]).all(|(&h, &q)| h.to_ascii_lowercase() == q)
        {
            return true;
        }
        i += 1;
    }
    false
}

impl EmojiCatalog {
    #[inline]
    fn shortcodes(&self, e: &EmojiEntry) -> &[&'static str] {
        let s = e.shortcodes_start as usize;
        &self.shortcode_pool[s..s + e.shortcodes_len as usize]
    }

    #[inline]
    fn aliases(&self, e: &EmojiEntry) -> &[&'static str] {
        let s = e.aliases_start as usize;
        &self.alias_pool[s..s + e.aliases_len as usize]
    }

    fn cell(&self, id: u16) -> EmojiCell {
        let e = &self.entries[id as usize];
        EmojiCell { id: e.id, glyph: e.glyph, shortcode: e.shortcode, name: e.name }
    }

    fn has_prefix_match(&self, q: &str) -> bool {
        if q.is_empty() {
            return false;
        }
        self.entries.iter().any(|e| {
            self.shortcodes(e).iter().any(|s| s.starts_with(q))
                || self.aliases(e).iter().any(|a| a.starts_with(q))
        })
    }

    fn exact_match(&self, q: &str, mru: &[u16]) -> Option<u16> {
        let mut best: Option<(u8, usize, u16)> = None;
        for e in &self.entries {
            let tier = if self.shortcodes(e).contains(&q) {
                0
            } else if self.aliases(e).contains(&q) {
                1
            } else {
                continue;
            };
            let rank = (tier, mru_pos(mru, e.id), e.id);
            if best.is_none_or(|b| rank < b) {
                best = Some(rank);
            }
        }
        best.map(|(_, _, id)| id)
    }

    #[inline]
    fn score_entry(&self, e: &EmojiEntry, q: &str) -> Option<u8> {
        let sc = self.shortcodes(e);
        let al = self.aliases(e);
        if sc.contains(&q) {
            Some(0)
        } else if sc.iter().any(|s| s.starts_with(q)) {
            Some(1)
        } else if al.contains(&q) {
            Some(2)
        } else if al.iter().any(|a| a.starts_with(q)) {
            Some(3)
        } else if name_word_prefix(e.name, q) {
            Some(4)
        } else if sc.iter().any(|s| s.contains(q)) || ascii_contains_lower(e.name, q) {
            Some(5)
        } else {
            None
        }
    }

    fn search_in(&self, subset: Option<&[u16]>, q: &str, mru: &[u16]) -> Vec<u16> {
        let mut scored: Vec<(u8, usize, u16)> = Vec::with_capacity(subset.map_or(64, |s| s.len()));
        if let Some(ids) = subset {
            for &id in ids {
                let e = &self.entries[id as usize];
                if let Some(tier) = self.score_entry(e, q) {
                    scored.push((tier, mru_pos(mru, e.id), e.id));
                }
            }
        } else {
            for e in &self.entries {
                if let Some(tier) = self.score_entry(e, q) {
                    scored.push((tier, mru_pos(mru, e.id), e.id));
                }
            }
        }
        scored.sort_unstable();
        scored.into_iter().map(|(_, _, id)| id).collect()
    }
}

fn name_word_prefix(name: &str, q_lower: &str) -> bool {
    if ascii_starts_with_lower(name, q_lower) {
        return true;
    }
    let bytes = name.as_bytes();
    for i in 1..bytes.len() {
        if !bytes[i - 1].is_ascii_alphanumeric() && bytes[i].is_ascii_alphanumeric() {
            if ascii_starts_with_lower(&name[i..], q_lower) {
                return true;
            }
        }
    }
    false
}

#[inline]
fn mru_pos(mru: &[u16], id: u16) -> usize {
    if mru.is_empty() {
        return usize::MAX;
    }
    mru.iter().position(|&x| x == id).unwrap_or(usize::MAX)
}

fn load_mru_ids(path: &std::path::Path, cat: &EmojiCatalog) -> Vec<u16> {
    let raw = suyan_core::load_emoji_mru_from(path);
    let mut out = Vec::with_capacity(MAX_MRU);
    for g in raw {
        if let Some(id) = resolve_glyph(&cat.by_glyph, &g) && !out.contains(&id) {
            out.push(id);
            if out.len() >= MAX_MRU {
                break;
            }
        }
    }
    out
}

struct History {
    path: Option<PathBuf>,
    ids: Option<Vec<u16>>,
    enabled: bool,
    dirty: bool,
}

impl History {
    fn new(path: Option<PathBuf>) -> Self {
        Self { path, ids: None, enabled: true, dirty: false }
    }

    fn configure(&mut self, enabled: bool) {
        self.enabled = enabled;
        self.apply_clear();
    }

    fn apply_clear(&mut self) {
        let Some(path) = &self.path else { return };
        let marker = path.with_extension("clear");
        if marker.exists() {
            self.ids = Some(Vec::new());
            self.dirty = false;
            if suyan_core::clear_emoji_files(path).is_ok() {
                let _ = std::fs::remove_file(marker);
            }
        }
    }

    fn list(&mut self) -> &mut Vec<u16> {
        self.ids.get_or_insert_with(|| {
            self.path.as_deref().map(|p| load_mru_ids(p, catalog())).unwrap_or_default()
        })
    }

    fn slice(&mut self) -> &[u16] {
        if self.enabled { self.list().as_slice() } else { &[] }
    }

    #[cfg(test)]
    fn snapshot(&mut self) -> Vec<u16> {
        self.slice().to_vec()
    }

    fn record(&mut self, id: u16) {
        if !self.enabled { return; }
        let list = self.list();
        if list.first() == Some(&id) { return; }
        list.retain(|&x| x != id);
        list.insert(0, id);
        list.truncate(MAX_MRU);
        self.dirty = true;
    }

    fn flush(&mut self) {
        if !self.dirty { return; }
        self.apply_clear();
        if !self.dirty { return; }
        let (Some(path), Some(ids)) = (&self.path, &self.ids) else { return };
        let cat = catalog();
        let glyphs: Vec<String> = ids.iter().map(|&id| cat.entries[id as usize].glyph.to_owned()).collect();
        self.dirty = suyan_core::save_emoji_mru_to(path, &glyphs).is_err();
        // A settings window may have requested a clear while writing the file.
        self.apply_clear();
    }
}

impl Drop for History {
    fn drop(&mut self) { self.flush(); }
}

pub enum EmojiAction {
    Stay,
    Commit(String),
    ToggleEnglish(String),
}

#[derive(Default)]
pub struct EmojiSession {
    active: bool,
    query: String,
    category: usize,
    page: usize,
    selected: usize,
    matches: Vec<u16>,
    #[cfg(test)]
    custom_mru: Option<RefCell<History>>,
}

impl EmojiSession {
    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn open(&mut self) {
        self.active = true;
        self.query.clear();
        self.category = 0;
        self.page = 0;
        self.selected = 0;
        self.refresh();
    }

    pub fn close(&mut self) {
        self.active = false;
        self.query.clear();
        self.page = 0;
        self.selected = 0;
        self.matches.clear();
    }

    pub fn preedit(&self) -> String {
        format!(":{}", self.query)
    }

    pub fn panel(&self) -> Option<EmojiPanel> {
        if !self.active {
            return None;
        }
        let cat = catalog();
        let total_matches = self.matches.len();
        let total_pages = total_matches.div_ceil(EMOJI_PAGE_SIZE).max(1);
        let page = self.page.min(total_pages - 1);
        let start = page * EMOJI_PAGE_SIZE;
        let end = (start + EMOJI_PAGE_SIZE).min(total_matches);
        let items: Vec<EmojiCell> = self.matches[start..end].iter().map(|&id| cat.cell(id)).collect();
        let selected = if items.is_empty() { 0 } else { self.selected.min(items.len() - 1) };
        Some(EmojiPanel {
            query: self.query.clone(),
            category: self.category,
            categories: EMOJI_CATEGORIES,
            page,
            total_pages,
            total_matches,
            selected,
            items,
        })
    }

    fn with_history<R>(&self, f: impl FnOnce(&mut History) -> R) -> R {
        #[cfg(test)]
        if let Some(history) = &self.custom_mru {
            return f(&mut history.borrow_mut());
        }
        HISTORY.with_borrow_mut(f)
    }

    fn refresh(&mut self) {
        self.refresh_with_subset(false);
    }

    fn refresh_with_subset(&mut self, narrow: bool) {
        let cat = catalog();
        if !self.query.is_empty() {
            let q = self.query.to_ascii_lowercase();
            let prev = if narrow { Some(self.matches.as_slice()) } else { None };
            self.matches = self.with_history(|h| cat.search_in(prev, &q, h.slice()));
        } else if self.category == 0 {
            self.matches = self.with_history(|h| {
                let mru = h.slice();
                let mut list = Vec::with_capacity(EMOJI_PAGE_SIZE.max(mru.len()));
                list.extend_from_slice(mru);
                for &id in &cat.groups[0] {
                    if !list.contains(&id) {
                        list.push(id);
                    }
                }
                list
            });
        } else {
            self.matches = cat.groups[self.category.min(9)].clone();
        }
        let total_pages = self.total_pages();
        if self.page >= total_pages {
            self.page = 0;
        }
        let page_len = self.page_len();
        self.selected = if page_len == 0 { 0 } else { self.selected.min(page_len - 1) };
    }

    fn total_pages(&self) -> usize {
        self.matches.len().div_ceil(EMOJI_PAGE_SIZE).max(1)
    }

    fn page_len(&self) -> usize {
        let start = self.page * EMOJI_PAGE_SIZE;
        self.matches.len().saturating_sub(start).min(EMOJI_PAGE_SIZE)
    }

    fn commit_id(&mut self, id: u16) -> EmojiAction {
        let glyph = catalog().entries[id as usize].glyph.to_owned();
        self.with_history(|h| h.record(id));
        self.close();
        EmojiAction::Commit(glyph)
    }

    fn pick_on_page(&mut self, idx: usize) -> EmojiAction {
        let global = self.page * EMOJI_PAGE_SIZE + idx;
        if let Some(&id) = self.matches.get(global) {
            self.commit_id(id)
        } else {
            EmojiAction::Stay
        }
    }

    fn push_query(&mut self, c: char) -> EmojiAction {
        if self.query.len() < MAX_QUERY_LEN {
            // Keep the original input for preedit and all literal commit paths.
            let narrow = !self.query.is_empty();
            self.query.push(c);
            self.page = 0;
            self.selected = 0;
            self.refresh_with_subset(narrow);
        }
        EmojiAction::Stay
    }

    pub fn handle(&mut self, key: Key, mut punct: impl FnMut(char) -> String) -> EmojiAction {
        use Key::*;
        match key {
            Char(':') => {
                if self.query.is_empty() {
                    self.close();
                    return EmojiAction::Commit(punct(':'));
                }
                let q = self.query.to_ascii_lowercase();
                if let Some(id) = self.with_history(|h| catalog().exact_match(&q, h.slice())) {
                    return self.commit_id(id);
                }
                let literal = format!(":{}:", self.query);
                self.close();
                EmojiAction::Commit(literal)
            }
            Esc => {
                self.close();
                EmojiAction::Commit(String::new())
            }
            Enter => {
                let literal = format!(":{}", self.query);
                self.close();
                EmojiAction::Commit(literal)
            }
            Shift => {
                let literal = format!(":{}", self.query);
                self.close();
                EmojiAction::ToggleEnglish(literal)
            }
            Back => {
                if self.query.pop().is_none() {
                    self.close();
                    return EmojiAction::Commit(String::new());
                }
                self.page = 0;
                self.selected = 0;
                self.refresh();
                EmojiAction::Stay
            }
            Space => {
                if self.page_len() > 0 {
                    self.pick_on_page(self.selected)
                } else {
                    let literal = format!(":{}", self.query);
                    self.close();
                    EmojiAction::Commit(literal)
                }
            }
            PickEmoji(id) => {
                if (id as usize) < catalog().entries.len() {
                    self.commit_id(id)
                } else {
                    EmojiAction::Stay
                }
            }
            EmojiTab(tab) => {
                self.query.clear();
                self.category = (tab as usize).min(EMOJI_CATEGORIES.len() - 1);
                self.page = 0;
                self.selected = 0;
                self.refresh();
                EmojiAction::Stay
            }
            NextTab => {
                self.query.clear();
                self.category = (self.category + 1) % EMOJI_CATEGORIES.len();
                self.page = 0;
                self.selected = 0;
                self.refresh();
                EmojiAction::Stay
            }
            PrevTab => {
                self.query.clear();
                self.category = (self.category + EMOJI_CATEGORIES.len() - 1) % EMOJI_CATEGORIES.len();
                self.page = 0;
                self.selected = 0;
                self.refresh();
                EmojiAction::Stay
            }
            Left | Right | Up | Down => {
                let total = self.matches.len();
                if total == 0 {
                    return EmojiAction::Stay;
                }
                let mut idx = (self.page * EMOJI_PAGE_SIZE + self.selected).min(total - 1);
                match key {
                    Left => idx = idx.saturating_sub(1),
                    Right => idx = (idx + 1).min(total - 1),
                    Up => {
                        if idx >= EMOJI_COLS {
                            idx -= EMOJI_COLS;
                        }
                    }
                    Down => {
                        if idx + EMOJI_COLS < total {
                            idx += EMOJI_COLS;
                        } else if idx / EMOJI_COLS < (total - 1) / EMOJI_COLS {
                            idx = total - 1;
                        }
                    }
                    _ => unreachable!(),
                }
                self.page = idx / EMOJI_PAGE_SIZE;
                self.selected = idx % EMOJI_PAGE_SIZE;
                EmojiAction::Stay
            }
            Home => {
                self.selected = 0;
                EmojiAction::Stay
            }
            End => {
                self.selected = self.page_len().saturating_sub(1);
                EmojiAction::Stay
            }
            Prev => {
                if self.page > 0 {
                    self.page -= 1;
                    self.selected = 0;
                }
                EmojiAction::Stay
            }
            Next | Char('=') => {
                if self.page + 1 < self.total_pages() {
                    self.page += 1;
                    self.selected = 0;
                }
                EmojiAction::Stay
            }
            Char('-') => {
                if self.query.is_empty() && self.page > 0 {
                    self.page -= 1;
                    self.selected = 0;
                    EmojiAction::Stay
                } else {
                    self.push_query('-')
                }
            }
            Char(c @ '1'..='9') => {
                let candidate = format!("{}{}", self.query, c);
                let allow_digit_query = if self.query.is_empty() {
                    catalog().has_prefix_match(&candidate.to_ascii_lowercase())
                } else {
                    (self.query.starts_with('+')
                        || self.query.starts_with('-')
                        || self.query.chars().all(|ch| ch.is_ascii_digit()))
                        && catalog().has_prefix_match(&candidate.to_ascii_lowercase())
                };
                if allow_digit_query {
                    self.push_query(c)
                } else {
                    self.pick_on_page((c as usize) - ('1' as usize))
                }
            }
            Char('0') => {
                if !self.query.is_empty() {
                    let candidate = format!("{}0", self.query);
                    if catalog().has_prefix_match(&candidate.to_ascii_lowercase()) {
                        return self.push_query('0');
                    }
                }
                EmojiAction::Stay
            }
            Char(c) if c.is_ascii_alphabetic() || matches!(c, '_' | '+') => self.push_query(c),
            Char(c) => {
                let mut text = format!(":{}", self.query);
                text.push_str(&punct(c));
                self.close();
                EmojiAction::Commit(text)
            }
            Numpad(c) => {
                let mut text = format!(":{}", self.query);
                text.push(c);
                self.close();
                EmojiAction::Commit(text)
            }
            _ => EmojiAction::Stay,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_session(path: Option<PathBuf>) -> EmojiSession {
        EmojiSession {
            custom_mru: Some(RefCell::new(History::new(path))),
            ..Default::default()
        }
    }

    fn cn_punct(c: char) -> String {
        if c == ':' { "：".into() } else { c.to_string() }
    }

    fn ascii_punct(c: char) -> String {
        c.to_string()
    }

    fn feed_str(s: &mut EmojiSession, text: &str) -> EmojiAction {
        let mut last = EmojiAction::Stay;
        for c in text.chars() {
            last = s.handle(Key::Char(c), cn_punct);
        }
        last
    }

    #[test]
    fn catalog_aliases_and_popular_all_resolve() {
        let cat = catalog();
        assert!(cat.entries.len() > 1000);
        for &g in POPULAR_GLYPHS {
            assert!(resolve_glyph(&cat.by_glyph, g).is_some(), "missing popular glyph {g}");
        }
        for &(g, list) in ALIASES {
            assert!(resolve_glyph(&cat.by_glyph, g).is_some(), "missing alias glyph {g}");
            assert!(!list.is_empty());
        }
        assert_eq!(cat.groups[0].len(), POPULAR_GLYPHS.len());
        for g in 1..10 {
            assert!(!cat.groups[g].is_empty(), "empty category {g}");
        }
    }

    #[test]
    fn double_colon_commits_punct_and_closes() {
        let mut s = test_session(None);
        s.open();
        assert!(s.is_active());
        assert_eq!(s.preedit(), ":");
        assert_eq!(s.panel().unwrap().items.len(), EMOJI_PAGE_SIZE);

        match s.handle(Key::Char(':'), cn_punct) {
            EmojiAction::Commit(t) => assert_eq!(t, "："),
            _ => panic!("expected Commit"),
        }
        assert!(!s.is_active());

        s.open();
        match s.handle(Key::Char(':'), ascii_punct) {
            EmojiAction::Commit(t) => assert_eq!(t, ":"),
            _ => panic!("expected Commit"),
        }
        assert!(!s.is_active());
    }

    #[test]
    fn shortcode_and_pinyin_search_and_closing_colon() {
        let mut s = test_session(None);
        s.open();
        feed_str(&mut s, "smile");
        let p = s.panel().unwrap();
        assert_eq!(p.query, "smile");
        assert_eq!(p.items[0].shortcode, "smile");
        assert_eq!(p.items[0].glyph, "😄");

        // Closing colon commits exact shortcode
        match s.handle(Key::Char(':'), cn_punct) {
            EmojiAction::Commit(g) => assert_eq!(g, "😄"),
            _ => panic!("expected 😄"),
        }
        assert!(!s.is_active());

        // Chinese pinyin search & closing colon
        for (kw, expected) in [("xiao", "😀"), ("zan", "👍"), ("huo", "🔥"), ("aixin", "❤️"), ("ku", "😎")] {
            let mut s = test_session(None);
            s.open();
            feed_str(&mut s, kw);
            let p = s.panel().unwrap();
            assert!(!p.items.is_empty(), "no matches for :{kw}");
            assert!(p.items.iter().any(|c| c.glyph == expected), "expected {expected} for :{kw}");
            match s.handle(Key::Char(':'), cn_punct) {
                EmojiAction::Commit(g) => assert!(!g.starts_with(':'), "expected emoji for :{kw}:, got {g}"),
                _ => panic!("expected Commit for :{kw}:"),
            }
        }

        // Unknown closing colon commits literal without trapping
        s.open();
        feed_str(&mut s, "notarealemoji");
        assert!(s.panel().unwrap().items.is_empty());
        match s.handle(Key::Char(':'), cn_punct) {
            EmojiAction::Commit(t) => assert_eq!(t, ":notarealemoji:"),
            _ => panic!("expected literal"),
        }
    }

    #[test]
    fn mixed_case_search_preserves_literal_input() {
        let mut s = test_session(None);
        s.open();
        feed_str(&mut s, "SmIlE");
        assert_eq!(s.preedit(), ":SmIlE");
        let p = s.panel().unwrap();
        assert_eq!(p.query, "SmIlE");
        assert_eq!(p.items[0].glyph, "😄");
        assert!(matches!(s.handle(Key::Char(':'), cn_punct), EmojiAction::Commit(t) if t == "😄"));

        s.open();
        feed_str(&mut s, "ZaN");
        assert!(matches!(s.handle(Key::Char(':'), cn_punct), EmojiAction::Commit(t) if t == "👍"));

        for (key, expected) in [
            (Key::Enter, ":NoSuchEmoji"),
            (Key::Space, ":NoSuchEmoji"),
            (Key::Char(':'), ":NoSuchEmoji:"),
            (Key::Char('!'), ":NoSuchEmoji!"),
            (Key::Numpad('/'), ":NoSuchEmoji/"),
        ] {
            s.open();
            feed_str(&mut s, "NoSuchEmojiX");
            s.handle(Key::Back, cn_punct);
            assert!(matches!(s.handle(key, cn_punct), EmojiAction::Commit(t) if t == expected));
        }
        s.open();
        feed_str(&mut s, "SmIlE");
        assert!(matches!(s.handle(Key::Shift, cn_punct), EmojiAction::ToggleEnglish(t) if t == ":SmIlE"));
    }

    #[test]
    fn numeric_shortcodes_and_digit_selection() {
        // :+1: -> 👍
        let mut s = test_session(None);
        s.open();
        match feed_str(&mut s, "+1:") {
            EmojiAction::Commit(g) => assert_eq!(g, "👍"),
            _ => panic!("expected 👍 for :+1:"),
        }

        // :-1: -> 👎
        s.open();
        match feed_str(&mut s, "-1:") {
            EmojiAction::Commit(g) => assert_eq!(g, "👎"),
            _ => panic!("expected 👎 for :-1:"),
        }

        // :100: -> 💯
        s.open();
        match feed_str(&mut s, "100:") {
            EmojiAction::Commit(g) => assert_eq!(g, "💯"),
            _ => panic!("expected 💯 for :100:"),
        }

        // :666: -> 🤙 (Chinese alias)
        s.open();
        match feed_str(&mut s, "666:") {
            EmojiAction::Commit(g) => assert_eq!(g, "🤙"),
            _ => panic!("expected 🤙 for :666:"),
        }

        // :e-mail: -> 📧 (hyphen inside query)
        s.open();
        match feed_str(&mut s, "e-mail:") {
            EmojiAction::Commit(g) => assert_eq!(g, "📧"),
            _ => panic!("expected 📧 for :e-mail:"),
        }

        // Non-numeric search mode: 1-9 picks candidate
        s.open();
        feed_str(&mut s, "smile");
        let second = s.panel().unwrap().items[1].glyph;
        match s.handle(Key::Char('2'), cn_punct) {
            EmojiAction::Commit(g) => assert_eq!(g, second),
            _ => panic!("expected 2nd candidate"),
        }
        assert!(!s.is_active());

        // Browse mode non-prefix digit ('4') picks 4th popular item
        s.open();
        let fourth = s.panel().unwrap().items[3].glyph;
        match s.handle(Key::Char('4'), cn_punct) {
            EmojiAction::Commit(g) => assert_eq!(g, fourth),
            _ => panic!("expected 4th browse item"),
        }
    }

    #[test]
    fn tabs_grid_navigation_and_paging() {
        let mut s = test_session(None);
        s.open();
        assert_eq!(s.panel().unwrap().category, 0);

        s.handle(Key::NextTab, cn_punct);
        assert_eq!(s.panel().unwrap().category, 1);
        s.handle(Key::PrevTab, cn_punct);
        assert_eq!(s.panel().unwrap().category, 0);
        s.handle(Key::PrevTab, cn_punct);
        assert_eq!(s.panel().unwrap().category, 9);
        s.handle(Key::EmojiTab(1), cn_punct);
        let p = s.panel().unwrap();
        assert_eq!(p.category, 1);
        assert!(p.total_pages > 1);

        // Grid moves: Right, Down, Up, Left
        s.handle(Key::Right, cn_punct);
        assert_eq!(s.panel().unwrap().selected, 1);
        s.handle(Key::Down, cn_punct);
        assert_eq!(s.panel().unwrap().selected, 1 + EMOJI_COLS);
        s.handle(Key::Up, cn_punct);
        assert_eq!(s.panel().unwrap().selected, 1);
        s.handle(Key::Left, cn_punct);
        assert_eq!(s.panel().unwrap().selected, 0);

        // Page wrap via Down from last row of page 0
        for _ in 0..5 {
            s.handle(Key::Down, cn_punct);
        }
        assert_eq!(s.panel().unwrap().page, 1);
        assert_eq!(s.panel().unwrap().selected, 0);

        // '-' on page > 0 turns back to page 0 without entering query
        s.handle(Key::Char('-'), cn_punct);
        let p = s.panel().unwrap();
        assert_eq!(p.page, 0);
        assert!(p.query.is_empty());

        // '=' turns forward to page 1, Prev turns back to 0
        s.handle(Key::Char('='), cn_punct);
        assert_eq!(s.panel().unwrap().page, 1);
        s.handle(Key::Prev, cn_punct);
        assert_eq!(s.panel().unwrap().page, 0);
    }

    #[test]
    fn empty_results_enter_esc_back_shift() {
        let mut s = test_session(None);
        s.open();
        feed_str(&mut s, "zzzznope");
        assert!(s.is_active());
        assert!(s.panel().unwrap().items.is_empty());

        // Enter commits literal ":zzzznope"
        match s.handle(Key::Enter, cn_punct) {
            EmojiAction::Commit(t) => assert_eq!(t, ":zzzznope"),
            _ => panic!("expected Commit"),
        }
        assert!(!s.is_active());

        // Esc cancels with empty commit
        s.open();
        feed_str(&mut s, "sm");
        match s.handle(Key::Esc, cn_punct) {
            EmojiAction::Commit(t) => assert!(t.is_empty()),
            _ => panic!("expected empty Commit"),
        }
        assert!(!s.is_active());

        // Back pops query then exits when empty
        s.open();
        feed_str(&mut s, "a");
        assert_eq!(s.preedit(), ":a");
        assert!(matches!(s.handle(Key::Back, cn_punct), EmojiAction::Stay));
        assert_eq!(s.preedit(), ":");
        assert!(matches!(s.handle(Key::Back, cn_punct), EmojiAction::Commit(t) if t.is_empty()));
        assert!(!s.is_active());

        // Shift toggles English and commits literal
        s.open();
        feed_str(&mut s, "abc");
        match s.handle(Key::Shift, cn_punct) {
            EmojiAction::ToggleEnglish(t) => assert_eq!(t, ":abc"),
            _ => panic!("expected ToggleEnglish"),
        }
        assert!(!s.is_active());
    }

    #[test]
    fn history_disable_clear_and_shutdown() {
        let dir = std::env::temp_dir().join(format!("suyan-history-test-{}", std::process::id()));
        let path = dir.join("emoji_mru.json");
        let _ = std::fs::remove_file(&path);
        let rocket = resolve_glyph(&catalog().by_glyph, "🚀").unwrap();
        let pizza = resolve_glyph(&catalog().by_glyph, "🍕").unwrap();
        {
            let mut h = History::new(Some(path.clone()));
            h.record(rocket);
            assert!(!path.exists());
        }
        // Shutdown before the first idle tick must still flush.
        let mut h = History::new(Some(path.clone()));
        h.configure(false);
        h.record(pizza);
        assert!(h.snapshot().is_empty());
        assert!(h.ids.is_none(), "disabled history must not be loaded");
        h.configure(true);
        assert_eq!(h.snapshot(), [rocket]);
        h.record(pizza);
        suyan_core::request_emoji_clear(&path).unwrap();
        h.flush();
        assert!(!path.exists(), "pending edits must not undo a clear");
        assert!(h.snapshot().is_empty());
        h.record(rocket);
        h.flush();
        assert_eq!(suyan_core::load_emoji_mru_from(&path), ["🚀"]);
        suyan_core::request_emoji_clear(&path).unwrap();
        h.configure(true);
        assert!(h.snapshot().is_empty());
        assert!(!path.with_extension("clear").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mru_ordering_and_persistence() {
        let dir = std::env::temp_dir().join(format!("suyan-mru-test-{}", std::process::id()));
        let path = dir.join("emoji_mru.json");
        let _ = std::fs::remove_file(&path);

        let mut s = test_session(Some(path.clone()));
        s.open();
        // Pick rocket 🚀 then pizza 🍕
        let rocket_id = resolve_glyph(&catalog().by_glyph, "🚀").unwrap();
        let pizza_id = resolve_glyph(&catalog().by_glyph, "🍕").unwrap();
        match s.handle(Key::PickEmoji(rocket_id), cn_punct) {
            EmojiAction::Commit(g) => assert_eq!(g, "🚀"),
            _ => panic!("expected 🚀"),
        }
        s.open();
        match s.handle(Key::PickEmoji(pizza_id), cn_punct) {
            EmojiAction::Commit(g) => assert_eq!(g, "🍕"),
            _ => panic!("expected 🍕"),
        }

        assert!(!path.exists(), "key dispatch should not write");
        s.with_history(History::flush);
        // Reload fresh session from persisted file: 🍕 must be #0, 🚀 #1
        let mut s2 = test_session(Some(path.clone()));
        s2.open();
        let items = s2.panel().unwrap().items;
        assert_eq!(items[0].glyph, "🍕");
        assert_eq!(items[1].glyph, "🚀");

        // Corrupt JSON file must be tolerated gracefully (falls back to curated popular emojis)
        std::fs::write(&path, b"{not valid json").unwrap();
        let mut s3 = test_session(Some(path.clone()));
        s3.open();
        assert_eq!(s3.panel().unwrap().items.len(), EMOJI_PAGE_SIZE);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
