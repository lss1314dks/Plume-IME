use suyan_core::{
    Frame, Key, TemplateNow, expand_template_with, preview_template,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlashTemplate {
    pub code: String,
    pub text: String,
}

pub enum SlashAction {
    Stay,
    Commit { text: String, caret: Option<i32> },
    ToggleEnglish(String),
    EnterLiteralPath(String),
}

#[derive(Default)]
pub struct SlashSession {
    buf: String,
    page: usize,
    selected: usize,
    navigated: bool,
}

impl SlashSession {
    pub fn open(&mut self) {
        self.buf.clear();
        self.buf.push('/');
        self.page = 0;
        self.selected = 0;
        self.navigated = false;
    }

    pub fn is_active(&self) -> bool {
        !self.buf.is_empty()
    }

    pub fn close(&mut self) {
        self.buf.clear();
        self.page = 0;
        self.selected = 0;
        self.navigated = false;
    }

    fn take_buf(&mut self) -> String {
        let out = std::mem::take(&mut self.buf);
        self.page = 0;
        self.selected = 0;
        self.navigated = false;
        out
    }

    fn matches_prefix(code: &str, prefix: &str) -> bool {
        code.len() >= prefix.len()
            && code
                .bytes()
                .zip(prefix.bytes())
                .all(|(a, b)| a.to_ascii_lowercase() == b.to_ascii_lowercase())
    }

    pub fn matching_indices(&self, templates: &[SlashTemplate]) -> Vec<usize> {
        if self.buf.is_empty() {
            return Vec::new();
        }
        let mut out: Vec<usize> = templates
            .iter()
            .enumerate()
            .filter(|(_, t)| Self::matches_prefix(&t.code, &self.buf))
            .map(|(i, _)| i)
            .collect();
        out.sort_by(|&a, &b| {
            let ta = &templates[a];
            let tb = &templates[b];
            let ea = ta.code.eq_ignore_ascii_case(&self.buf);
            let eb = tb.code.eq_ignore_ascii_case(&self.buf);
            eb.cmp(&ea)
                .then_with(|| ta.code.len().cmp(&tb.code.len()))
                .then_with(|| ta.code.cmp(&tb.code))
        });
        out
    }

    fn has_prefix_match(templates: &[SlashTemplate], candidate: &str) -> bool {
        templates
            .iter()
            .any(|t| Self::matches_prefix(&t.code, candidate))
    }

    pub fn frame(
        &self,
        templates: &[SlashTemplate],
        page_size: usize,
        english: bool,
        wide: bool,
        now: TemplateNow,
    ) -> Frame {
        let page_size = page_size.max(1);
        let matches = self.matching_indices(templates);
        let total = matches.len();
        let max_page = total.saturating_sub(1) / page_size;
        let page = self.page.min(max_page);
        let start = page * page_size;
        let choices: Vec<String> = matches
            .iter()
            .skip(start)
            .take(page_size)
            .map(|&idx| {
                let t = &templates[idx];
                format!("{} · {}", t.code, preview_template(&t.text, now, 28))
            })
            .collect();
        let more = start + choices.len() < total;
        let selected = if choices.is_empty() {
            0
        } else {
            self.selected.min(choices.len() - 1)
        };
        let caret = self.buf.encode_utf16().count() as i32;
        Frame {
            eaten: true,
            commit: String::new(),
            preedit: self.buf.clone(),
            caret,
            choices,
            selected,
            page,
            more,
            english,
            wide,
            emoji: false,
            mixed_edit: false,
            commit_caret: None,
            serial: 0,
        }
    }

    fn expand_match<C>(
        &mut self,
        templates: &[SlashTemplate],
        matches: &[usize],
        abs_idx: usize,
        now: TemplateNow,
        read_clipboard: C,
    ) -> SlashAction
    where
        C: FnOnce() -> Option<String>,
    {
        let Some(&tpl_idx) = matches.get(abs_idx) else {
            return SlashAction::Stay;
        };
        let expanded = expand_template_with(&templates[tpl_idx].text, now, read_clipboard);
        self.close();
        SlashAction::Commit {
            text: expanded.text,
            caret: expanded.caret,
        }
    }

    pub fn handle<P, C>(
        &mut self,
        key: Key,
        templates: &[SlashTemplate],
        page_size: usize,
        now: TemplateNow,
        mut punct: P,
        read_clipboard: C,
    ) -> SlashAction
    where
        P: FnMut(char) -> String,
        C: FnOnce() -> Option<String>,
    {
        use Key::*;
        let page_size = page_size.max(1);
        match key {
            Esc => {
                self.close();
                SlashAction::Commit {
                    text: String::new(),
                    caret: None,
                }
            }
            Enter => {
                let lit = self.take_buf();
                SlashAction::Commit {
                    text: lit,
                    caret: None,
                }
            }
            Shift => {
                let lit = self.take_buf();
                SlashAction::ToggleEnglish(lit)
            }
            Back => {
                self.buf.pop();
                if self.buf.is_empty() {
                    self.close();
                    SlashAction::Commit {
                        text: String::new(),
                        caret: None,
                    }
                } else {
                    self.page = 0;
                    self.selected = 0;
                    self.navigated = false;
                    SlashAction::Stay
                }
            }
            Char('/') => {
                if self.buf == "/" {
                    self.close();
                    SlashAction::Commit {
                        text: "//".into(),
                        caret: None,
                    }
                } else {
                    let mut lit = self.take_buf();
                    lit.push('/');
                    SlashAction::EnterLiteralPath(lit)
                }
            }
            Space => {
                let matches = self.matching_indices(templates);
                if !matches.is_empty() && (self.buf.len() > 1 || self.navigated) {
                    let max_page = matches.len().saturating_sub(1) / page_size;
                    let page = self.page.min(max_page);
                    let start = page * page_size;
                    let page_len = matches.len().saturating_sub(start).min(page_size);
                    let sel = self.selected.min(page_len.saturating_sub(1));
                    self.expand_match(templates, &matches, start + sel, now, read_clipboard)
                } else {
                    let mut lit = self.take_buf();
                    lit.push(' ');
                    SlashAction::Commit {
                        text: lit,
                        caret: None,
                    }
                }
            }
            Pick(k) => {
                let matches = self.matching_indices(templates);
                let max_page = matches.len().saturating_sub(1) / page_size;
                let page = self.page.min(max_page);
                let abs = page * page_size + k;
                self.expand_match(templates, &matches, abs, now, read_clipboard)
            }
            Char(c @ '1'..='9') => {
                let mut candidate = self.buf.clone();
                candidate.push(c);
                if self.buf.len() < 64 && Self::has_prefix_match(templates, &candidate) {
                    self.buf.push(c);
                    self.page = 0;
                    self.selected = 0;
                    self.navigated = false;
                    SlashAction::Stay
                } else {
                    let matches = self.matching_indices(templates);
                    let max_page = matches.len().saturating_sub(1) / page_size;
                    let page = self.page.min(max_page);
                    let k = c as usize - '1' as usize;
                    let abs = page * page_size + k;
                    if abs < matches.len() {
                        self.expand_match(templates, &matches, abs, now, read_clipboard)
                    } else if self.buf.len() < 64 {
                        self.buf.push(c);
                        self.page = 0;
                        self.selected = 0;
                        self.navigated = false;
                        SlashAction::Stay
                    } else {
                        SlashAction::Stay
                    }
                }
            }
            Down => {
                let matches = self.matching_indices(templates);
                if !matches.is_empty() {
                    let max_page = matches.len().saturating_sub(1) / page_size;
                    let page = self.page.min(max_page);
                    let start = page * page_size;
                    let page_len = matches.len().saturating_sub(start).min(page_size);
                    if self.selected + 1 < page_len {
                        self.selected += 1;
                    } else if page < max_page {
                        self.page = page + 1;
                        self.selected = 0;
                    }
                    self.navigated = true;
                }
                SlashAction::Stay
            }
            Up => {
                let matches = self.matching_indices(templates);
                if !matches.is_empty() {
                    let max_page = matches.len().saturating_sub(1) / page_size;
                    let page = self.page.min(max_page);
                    if self.selected > 0 {
                        self.selected -= 1;
                    } else if page > 0 {
                        self.page = page - 1;
                        self.selected = page_size - 1;
                    }
                    self.navigated = true;
                }
                SlashAction::Stay
            }
            Next | Char('=') => {
                let matches = self.matching_indices(templates);
                if !matches.is_empty() {
                    let max_page = matches.len().saturating_sub(1) / page_size;
                    if self.page < max_page {
                        self.page += 1;
                        self.selected = 0;
                    }
                    self.navigated = true;
                } else if matches!(key, Char('=')) {
                    let mut lit = self.take_buf();
                    lit.push('=');
                    return SlashAction::EnterLiteralPath(lit);
                }
                SlashAction::Stay
            }
            Prev | Char('-') => {
                let matches = self.matching_indices(templates);
                if matches!(key, Char('-')) {
                    let mut candidate = self.buf.clone();
                    candidate.push('-');
                    if matches.is_empty() || Self::has_prefix_match(templates, &candidate) {
                        if self.buf.len() < 64 {
                            self.buf.push('-');
                            self.page = 0;
                            self.selected = 0;
                            self.navigated = false;
                        }
                        return SlashAction::Stay;
                    }
                }
                if !matches.is_empty() {
                    if self.page > 0 {
                        self.page -= 1;
                        self.selected = 0;
                    } else {
                        self.selected = 0;
                    }
                    self.navigated = true;
                }
                SlashAction::Stay
            }
            Char(c) if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') => {
                if self.buf.len() < 64 {
                    self.buf.push(c);
                    self.page = 0;
                    self.selected = 0;
                    self.navigated = false;
                }
                SlashAction::Stay
            }
            Char(c) | Numpad(c) => {
                let matches = self.matching_indices(templates);
                if self.buf.len() > 1
                    && matches.is_empty()
                    && matches!(c, '.' | '\\' | ':' | '?' | '&' | '=' | '#')
                {
                    let mut lit = self.take_buf();
                    lit.push(c);
                    SlashAction::EnterLiteralPath(lit)
                } else {
                    let suffix = if matches!(key, Numpad(_)) {
                        c.to_string()
                    } else {
                        punct(c)
                    };
                    let mut lit = self.take_buf();
                    lit.push_str(&suffix);
                    SlashAction::Commit {
                        text: lit,
                        caret: None,
                    }
                }
            }
            _ => SlashAction::Stay,
        }
    }
}
