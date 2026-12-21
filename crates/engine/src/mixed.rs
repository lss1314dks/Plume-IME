use super::{
    CString, Frame, HashMap, receive, sy_free, sy_new, sy_pick, sy_set_input, sy_snapshot,
};
use std::sync::OnceLock;
use suyan_core::{DomainPacks, PackPriority, packs};

#[derive(Default)]
struct Terms {
    by_initial: HashMap<u8, Vec<(String, &'static str)>>,
    fixed: std::collections::HashSet<String>,
    vocabulary: HashMap<String, &'static str>,
}

fn terms() -> &'static Terms {
    static TERMS: OnceLock<Terms> = OnceLock::new();
    TERMS.get_or_init(|| {
        let mut terms = Terms::default();
        for (alias, name) in include_str!("../../../resources/technical.tsv")
            .lines()
            .filter_map(|s| s.split_once('\t'))
            .filter(|(_, v)| v.is_ascii())
            .chain([
                ("go", "Go"),
                ("intellijidea", "IntelliJ IDEA"),
                ("nginx", "Nginx"),
                ("websocket", "WebSocket"),
                ("jwt", "JWT"),
                ("tls", "TLS"),
                ("toml", "TOML"),
                ("css", "CSS"),
                ("npm", "npm"),
                ("curl", "curl"),
                ("grep", "grep"),
                ("ssh", "ssh"),
                ("yarn", "yarn"),
                ("git", "git"),
                ("cd", "cd"),
                ("ls", "ls"),
                ("rm", "rm"),
                ("ts", "ts"),
                ("py", "py"),
                ("rs", "rs"),
            ])
        {
            terms
                .by_initial
                .entry(alias.as_bytes()[0])
                .or_default()
                .push((alias.into(), name));
        }
        for line in include_str!("../../../resources/dev_tools.dict.yaml")
            .lines()
            .chain(include_str!("../../../resources/dev_mixed.dict.yaml").lines())
        {
            let mut fields = line.split('\t');
            let (Some(word), Some(code)) = (fields.next(), fields.next()) else {
                continue;
            };
            terms.fixed.insert(code.to_ascii_lowercase());
            let suffix = word.trim_start_matches(|c: char| c.is_ascii());
            let prefix = word[..word.len() - suffix.len()].replace([' ', '.'], "");
            if !prefix.is_empty()
                && suffix.chars().count() >= 2
                && !suffix.chars().any(|c| c.is_ascii())
                && let Some(spelling) = code.strip_prefix(&prefix)
                && !spelling.is_empty()
                && spelling.bytes().all(|b| b.is_ascii_lowercase())
            {
                terms.vocabulary.entry(spelling.into()).or_insert(suffix);
            }
            for name in word.split(|c: char| !c.is_ascii()).map(str::trim) {
                let alias: String = name
                    .bytes()
                    .filter(u8::is_ascii_alphabetic)
                    .map(|b| b.to_ascii_lowercase() as char)
                    .collect();
                if alias.len() < 2 || name.bytes().any(|b| b.is_ascii_digit()) {
                    continue;
                }
                let bucket = terms.by_initial.entry(alias.as_bytes()[0]).or_default();
                if !bucket.iter().any(|(key, _)| key == &alias) {
                    bucket.push((alias, name));
                }
            }
        }
        for bucket in terms.by_initial.values_mut() {
            bucket.sort_by_key(|(key, _)| std::cmp::Reverse(key.len()));
        }
        terms
    })
}

// The scratch session never selects in the active composition or learns fragments.
pub(super) struct Decoder {
    id: usize,
    cache: HashMap<String, Vec<String>>,
}
impl Drop for Decoder {
    fn drop(&mut self) {
        if self.id != 0 {
            unsafe { sy_free(self.id) }
        }
    }
}
impl Decoder {
    pub(super) fn new() -> Self {
        terms();
        Self {
            id: unsafe { sy_new(0, 0) },
            cache: HashMap::new(),
        }
    }

    // Never offer an unconsumed prefix as a complete replacement.
    fn chinese(&mut self, input: &str) -> Option<&[String]> {
        if input.is_empty() || !input.bytes().all(|b| b.is_ascii_lowercase()) || self.id == 0 {
            return None;
        }
        if !self.cache.contains_key(input) {
            let code = CString::new(input).ok()?;
            let mut menu = Frame::default();
            let mut options = Vec::new();
            unsafe {
                if sy_set_input(self.id, code.as_ptr()) == 0 {
                    return None;
                }
                sy_snapshot(self.id, 0, 4, std::ptr::from_mut(&mut menu).cast(), receive);
                for (i, candidate) in menu.choices.iter().enumerate() {
                    if candidate.is_ascii() || options.contains(candidate) {
                        continue;
                    }
                    if i > 0 && candidate.chars().count() < menu.choices[0].chars().count() {
                        continue;
                    }
                    if i > 0 && sy_set_input(self.id, code.as_ptr()) == 0 {
                        break;
                    }
                    if sy_pick(self.id, i as i32) == 0 {
                        break;
                    }
                    let mut f = Frame::default();
                    sy_snapshot(self.id, 0, 1, std::ptr::from_mut(&mut f).cast(), receive);
                    if f.preedit.is_empty() && f.commit == *candidate {
                        options.push(f.commit)
                    }
                    if options.len() == 3 {
                        break;
                    }
                }
            }
            if self.cache.len() >= 96 {
                self.cache.clear()
            }
            self.cache.insert(input.into(), options);
        }
        Some(self.cache.get(input)?.as_slice())
    }

    // Only vary one fragment at a time; avoid a Cartesian product of homophones.
    fn append(&mut self, lines: &mut Vec<String>, input: &str, after_term: bool) -> Option<()> {
        if input.is_empty() {
            return Some(());
        }
        let mut candidates = Vec::new();
        if after_term && input == "dezhi" {
            candidates.push("的值")
        }
        if let Some(&word) = terms().vocabulary.get(input) {
            candidates.push(word)
        }
        for v in self.chinese(input)? {
            if !candidates.contains(&v.as_str()) {
                candidates.push(v)
            }
        }
        let best = *candidates.first()?;
        let prefix = lines[0].clone();
        for s in lines.iter_mut() {
            s.push_str(best)
        }
        for (i, alt) in candidates.iter().skip(1).take(2).enumerate() {
            lines.insert(1 + i, format!("{prefix}{alt}"));
        }
        lines.truncate(3);
        Some(())
    }

    pub(super) fn compose(
        &mut self,
        raw: &str,
        choices: &[String],
        packs: DomainPacks,
    ) -> Option<(usize, Vec<String>)> {
        let (ambiguous, parts) = split(raw, packs)?;
        let mut lines = vec![String::new()];
        for (i, part) in parts.iter().enumerate() {
            match part {
                Part::Pinyin(s) => self.append(&mut lines, s, i != 0)?,
                Part::Literal(s) => {
                    for line in &mut lines {
                        line.push_str(s)
                    }
                }
            }
        }
        lines.retain(|s| s != raw && !choices.contains(s));
        (!lines.is_empty()).then_some((usize::from(ambiguous && !choices.is_empty()), lines))
    }
}

enum Part<'a> {
    Pinyin(&'a str),
    Literal(&'a str),
}

fn split(raw: &str, enabled_packs: DomainPacks) -> Option<(bool, Vec<Part<'_>>)> {
    let mut parts = Vec::new();
    if raw.contains('\'') {
        let mut parts = raw.split('\'');
        let (left, name, right) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some()
            || (left.is_empty() && right.is_empty())
            || !name.starts_with(|c: char| c.is_ascii_alphabetic())
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            || !name.bytes().any(|b| b.is_ascii_uppercase() || b == b'_')
        {
            return None;
        }
        let mut segments = Vec::new();
        if !left.is_empty() {
            segments.push(Part::Pinyin(left))
        }
        segments.push(Part::Literal(name));
        if !right.is_empty() {
            segments.push(Part::Pinyin(right))
        }
        return Some((false, segments));
    }
    if raw.len() < 3 || !raw.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let dict = terms();
    let lower = raw.to_ascii_lowercase();
    let has_case = lower != raw;
    if dict.fixed.contains(&lower) {
        return None;
    }
    let mut start = 0;
    let mut pos = 0;

    let mut rank = 0;
    let mut count = 0;
    while pos < raw.len() {
        let short_context = [
            "yong", "yunxing", "shuru", "zhixing", "zhege", "chakan", "jiancha",
        ]
        .iter()
        .any(|prefix| raw[..pos].ends_with(prefix));
        let base_found = dict
            .by_initial
            .get(&lower.as_bytes()[pos])
            .and_then(|bucket| {
                bucket.iter().find(|(key, name)| {
                    lower[pos..].starts_with(key)
                        && (raw[pos..pos + key.len()]
                            .bytes()
                            .all(|b| b.is_ascii_lowercase())
                            || raw[pos..pos + key.len()]
                                .bytes()
                                .all(|b| b.is_ascii_uppercase())
                            || raw[pos..pos + key.len()] == name.replace([' ', '.'], ""))
                        && (key.len() >= 3
                            || (short_context
                                && matches!(key.as_str(), "ls" | "cd" | "rm" | "ts" | "py" | "rs"))
                            || &raw[pos..pos + key.len()] == "Go"
                            || raw[pos..pos + key.len()]
                                .bytes()
                                .all(|b| b.is_ascii_uppercase()))
                })
            })
            .map(|(key, name)| (key.as_str(), *name, false));
        let pack_found = if enabled_packs.any_enabled() {
            packs::bucket_by_initial(lower.as_bytes()[pos])
                .iter()
                .find(|term| {
                    enabled_packs.is_enabled(term.pack)
                        && lower[pos..].starts_with(term.alias)
                        && (raw[pos..pos + term.alias.len()]
                            .bytes()
                            .all(|b| b.is_ascii_lowercase())
                            || raw[pos..pos + term.alias.len()]
                                .bytes()
                                .all(|b| b.is_ascii_uppercase())
                            || raw[pos..pos + term.alias.len()]
                                == term.canonical.replace([' ', '.', '-', '/'], ""))
                        && (term.priority == PackPriority::Primary && term.alias.len() >= 3
                            || (short_context && term.alias.len() >= 2)
                            || raw[pos..pos + term.alias.len()]
                                .bytes()
                                .all(|b| b.is_ascii_uppercase()))
                })
                .map(|term| {
                    (
                        term.alias,
                        term.canonical,
                        term.priority == PackPriority::Secondary,
                    )
                })
        } else {
            None
        };
        let found = match (base_found, pack_found) {
            (Some(b), Some(p)) if p.0.len() > b.0.len() => Some(p),
            (Some(b), _) => Some(b),
            (None, Some(p)) => Some(p),
            (None, None) => None,
        };
        let ident = if has_case {
            identifier(&raw[pos..])
        } else {
            None
        };
        let (typed, name, ambiguous) = if let Some(name) =
            ident.filter(|n| found.is_none_or(|(key, _, _)| n.len() > key.len()))
        {
            (name, name, false)
        } else if let Some((key, name, is_secondary)) = found {
            let typed = &raw[pos..pos + key.len()];
            (
                typed,
                name,
                is_secondary || ((key.len() <= 3 || typed == name) && typed == key),
            )
        } else {
            pos += 1;
            continue;
        };
        if start < pos {
            parts.push(Part::Pinyin(&raw[start..pos]))
        } else if count > 0 {
            parts.push(Part::Literal(" "))
        }
        if ambiguous {
            rank = 1
        }
        parts.push(Part::Literal(name));
        pos += typed.len();
        start = pos;
        count += 1;
    }
    if count == 0 {
        return None;
    }
    if start < raw.len() {
        parts.push(Part::Pinyin(&raw[start..]))
    }
    Some((rank != 0, parts))
}

// Accept familiar identifier components only. Unrecognized names can use quotes.
fn identifier(raw: &str) -> Option<&str> {
    const STEMS: &[&str] = &[
        "use", "get", "set", "my", "max", "min", "user", "request", "response", "foo", "camel",
        "Pascal", "Http", "HTTP", "Api", "is", "has", "fetch", "update", "current", "default",
    ];
    const PARTS: &[&str] = &[
        "State",
        "Value",
        "Name",
        "Count",
        "Retry",
        "Client",
        "Server",
        "Data",
        "User",
        "Info",
        "Case",
        "Bar",
        "Var",
        "Id",
        "ID",
        "Key",
        "Token",
        "Size",
        "Time",
        "Timeout",
        "Config",
        "List",
        "Item",
        "Result",
        "Enabled",
        "Status",
        "Error",
        "Message",
        "Handler",
        "Model",
        "Controller",
        "Service",
        "Manager",
        "Type",
        "Code",
        "URL",
        "Url",
    ];
    let stem = STEMS.iter().find(|v| raw.starts_with(**v))?;
    let mut end = stem.len();
    while let Some(part) = PARTS.iter().find(|v| raw[end..].starts_with(**v)) {
        end += part.len()
    }
    (end > stem.len()).then_some(&raw[..end])
}

// Keep only choice indices, never a shared native cursor. The broker can switch
// windows between two keys, so every edit reconstructs the scratch composition.
pub(super) struct Edit {
    pub(super) original: Frame,
    pub(super) raw: String,
    picks: Vec<usize>,
}

impl Edit {
    pub(super) fn new(original: Frame, raw: String) -> Self {
        Self {
            original,
            raw,
            picks: Vec::new(),
        }
    }

    pub(super) fn render(
        &self,
        decoder: &mut Decoder,
        page: usize,
        size: usize,
        packs: DomainPacks,
    ) -> Option<Frame> {
        let (_, parts) = split(&self.raw, packs)?;
        let mut prefix = String::new();
        let mut picks = self.picks.iter();
        let id = decoder.id;
        if id == 0 {
            return None;
        }
        for (i, part) in parts.iter().enumerate() {
            let code = match part {
                Part::Literal(s) => {
                    prefix.push_str(s);
                    continue;
                }
                Part::Pinyin(s) => CString::new(*s).ok()?,
            };
            if unsafe { sy_set_input(id, code.as_ptr()) } == 0 {
                return None;
            }
            loop {
                let pick = picks.next();
                if let Some(&index) = pick
                    && unsafe { sy_pick(id, index as i32) } == 0
                {
                    return None;
                }
                let mut f = Frame {
                    eaten: true,
                    wide: self.original.wide,
                    mixed_edit: true,
                    ..Default::default()
                };
                let offset = if pick.is_none() { page * size } else { 0 };
                unsafe {
                    sy_snapshot(
                        id,
                        offset as i32,
                        (size + 1) as i32,
                        std::ptr::from_mut(&mut f).cast(),
                        receive,
                    )
                }
                if !f.commit.is_empty() {
                    prefix.push_str(&f.commit);
                    break;
                }
                if f.choices.is_empty() {
                    return None;
                }
                if pick.is_some() {
                    continue;
                }
                f.page = page;
                f.more |= f.choices.len() > size;
                f.choices.truncate(size);
                f.caret += prefix.encode_utf16().count() as i32;
                f.preedit.insert_str(0, &prefix);
                for later in &parts[i + 1..] {
                    match later {
                        Part::Pinyin(s) | Part::Literal(s) => f.preedit.push_str(s),
                    }
                }
                return Some(f);
            }
        }
        Some(Frame {
            eaten: true,
            commit: prefix,
            wide: self.original.wide,
            ..Default::default()
        })
    }
    fn cancel(&self) -> Frame {
        let mut f = self.original.clone();
        f.mixed_edit = false;
        f
    }
    pub(super) fn handle(
        &mut self,
        decoder: &mut Decoder,
        key: &super::Key,
        current: &Frame,
        size: usize,
        packs: DomainPacks,
    ) -> Frame {
        use super::Key::*;
        let mut page = current.page;
        let mut selected = current.selected;
        let mut refresh = false;
        let pick = match *key {
            Esc => return self.cancel(),
            Back | PrevTab => {
                if self.picks.pop().is_none() {
                    return self.cancel();
                }
                refresh = true;
                page = 0;
                None
            }
            Space | NextTab => Some(selected),
            Pick(i) => Some(i),
            Char(c @ '1'..='9') => Some(c as usize - 49),
            Next | Char('=') if current.more => {
                page += 1;
                refresh = true;
                None
            }
            Prev | Char('-') if page > 0 => {
                page -= 1;
                refresh = true;
                None
            }
            Up => {
                selected = selected.saturating_sub(1);
                None
            }
            Down => {
                selected = (selected + 1).min(current.choices.len().saturating_sub(1));
                None
            }
            _ => None,
        };
        if let Some(i) = pick
            && i < current.choices.len()
        {
            self.picks.push(page * size + i);
            refresh = true;
            page = 0;
        }
        if !refresh {
            let mut f = current.clone();
            f.selected = selected;
            return f;
        }
        self.render(decoder, page, size, packs)
            .unwrap_or_else(|| self.cancel())
    }
}
