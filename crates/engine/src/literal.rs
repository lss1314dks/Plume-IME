use suyan_core::{Frame, Key};

const MAX_LITERAL_LEN: usize = 256;

const URL_SCHEMES: &[&str] = &[
    "http", "https", "ftp", "ftps", "ws", "wss", "file", "ssh", "mailto",
];

// Curated ambiguous commands, file extensions, and developer acronyms.
// Kept sorted so binary_search is O(log N) with zero allocations.
const AMBIGUOUS_DEV_TOKENS: &[&str] = &[
    "ai", "api", "awk", "aws", "bash", "bat", "bun", "cargo", "cat", "cd", "chmod", "chown", "ci",
    "clang", "cli", "cmake", "cmd", "code", "cp", "cpu", "css", "curl", "db", "deno", "dev",
    "dig", "dns", "docker", "dotnet", "echo", "env", "eslint", "export", "fd", "ffmpeg", "fzf",
    "gcc", "gh", "git", "go", "gpu", "gradle", "grep", "gui", "helm", "html", "htop", "http",
    "https", "ide", "ifconfig", "ime", "io", "ipconfig", "java", "javac", "jest", "jq", "js",
    "json", "jwt", "k8s", "kill", "kubectl", "llm", "ls", "make", "mcp", "mkdir", "mv", "mvn",
    "mysql", "netstat", "nginx", "node", "npm", "npx", "nvim", "os", "ping", "pip", "pnpm", "pr",
    "prettier", "ps", "psql", "pwd", "pwsh", "py", "pytest", "ram", "redis", "rg", "rm", "rs",
    "rsync", "ruff", "rustc", "rustup", "scp", "sdk", "sed", "sh", "sql", "sqlite", "ssh", "ssl",
    "sudo", "tar", "tcp", "terraform", "tls", "tmux", "toml", "top", "ts", "tsc", "tsf", "tsx",
    "udp", "ui", "unzip", "uv", "ux", "vim", "vite", "vitest", "wget", "wsl", "xml", "yaml",
    "yarn", "yq", "zip", "zsh",
];

pub fn is_url_scheme(raw: &str) -> bool {
    URL_SCHEMES.iter().any(|s| raw.eq_ignore_ascii_case(s))
}

pub fn is_ambiguous_dev_token(raw: &str) -> bool {
    if raw.is_empty() || raw.len() > 16 || !raw.bytes().all(|b| b.is_ascii_alphabetic()) {
        return false;
    }
    let lower = raw.to_ascii_lowercase();
    AMBIGUOUS_DEV_TOKENS.binary_search(&lower.as_str()).is_ok()
}

/// Decide whether to inject the raw ASCII input as a candidate on page 0.
/// Returns the visual insertion index (`0` or `1`), or `None` if no injection is needed.
pub fn should_inject_literal_candidate(
    raw: &str,
    has_prefix: bool,
    choices: &[String],
) -> Option<usize> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    if choices.iter().any(|c| c == raw) {
        return None;
    }

    let bytes = raw.as_bytes();
    let upper_count = bytes.iter().filter(|b| b.is_ascii_uppercase()).count();
    if upper_count > 0 {
        if choices.is_empty() {
            return Some(0);
        }
        if has_prefix {
            return Some(1);
        }
        let has_internal_upper = bytes[1..].iter().any(|b| b.is_ascii_uppercase());
        if has_internal_upper || upper_count >= 2 {
            return Some(0);
        }
        return Some(1);
    }

    if is_ambiguous_dev_token(raw) {
        return Some(usize::from(!choices.is_empty()));
    }

    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum LiteralKind {
    Url,
    DrivePending { fallback_zh: Option<String> },
    DrivePath { fallback_zh: Option<String> },
    HostPort { from_slash: bool },
    Identifier { fallback_zh: Option<String> },
}

pub enum LiteralAction {
    Stay,
    Commit(String),
    ToggleEnglish(String),
    RevertToRime(String),
}

#[derive(Clone, Debug)]
pub struct LiteralSession {
    kind: LiteralKind,
    buf: String,
    cursor: usize,
    selected: usize,
    mixed: Vec<String>,
}

impl LiteralSession {
    /// Attempt to enter literal protection from an active pure-ASCII Rime composition.
    pub fn try_enter_from_composition(
        raw: &str,
        key: &Key,
        top_choice: Option<&str>,
        mut punct: impl FnMut(char) -> String,
    ) -> Option<Self> {
        if matches!(key, Key::Char('_')) && raw.matches('\'').count()==1
            && raw.bytes().all(|b|b.is_ascii_alphabetic() || b==b'\'') {
            return Some(Self::new(LiteralKind::Identifier {fallback_zh:None}, format!("{raw}_")));
        }
        if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_alphabetic()) {
            return None;
        }
        let fallback_with = |c: char, p: &mut dyn FnMut(char) -> String| -> Option<String> {
            let top = top_choice?;
            if top.is_ascii() {
                return None;
            }
            let mut out = top.to_owned();
            out.push_str(&p(c));
            Some(out)
        };

        match key {
            Key::Char(':') if is_url_scheme(raw) => Some(Self::new(LiteralKind::Url, format!("{raw}:"))),
            Key::Char('.') if raw.eq_ignore_ascii_case("www") => {
                Some(Self::new(LiteralKind::Url, format!("{raw}.")))
            }
            Key::Char(':') if raw.eq_ignore_ascii_case("localhost") => {
                Some(Self::new(LiteralKind::HostPort { from_slash: false }, format!("{raw}:")))
            }
            Key::Char(':') if raw.len() == 1 => {
                let fallback_zh = fallback_with(':', &mut punct);
                Some(Self::new(
                    LiteralKind::DrivePending { fallback_zh },
                    format!("{raw}:"),
                ))
            }
            Key::Char('_') => {
                let fallback_zh = fallback_with('_', &mut punct);
                Some(Self::new(
                    LiteralKind::Identifier { fallback_zh },
                    format!("{raw}_"),
                ))
            }
            _ => None,
        }
    }

    pub fn enter_ip_slash() -> Self {
        Self::new(LiteralKind::HostPort { from_slash: true }, "/".to_owned())
    }

    pub fn enter_path(buf: String) -> Self {
        Self::new(LiteralKind::Url, buf)
    }

    fn new(kind: LiteralKind, buf: String) -> Self {
        let cursor = buf.len();
        Self {
            kind,
            buf,
            cursor,
            selected: 0,
            mixed:Vec::new(),
        }
    }

    pub fn refresh_mixed(
        &mut self,
        decoder: &mut super::mixed::Decoder,
        packs: suyan_core::DomainPacks,
    ) {
        if !matches!(self.kind,LiteralKind::Identifier{..}) || !self.buf.contains('\'') {self.mixed.clear();return}
        self.mixed=decoder.compose(&self.buf,&[],packs).map(|(_,v)|v).unwrap_or_default();
        self.selected=0;
    }

    pub fn buf(&self) -> &str {
        &self.buf
    }

    fn choices(&self) -> Vec<String> {
        if !self.mixed.is_empty() {return self.mixed.iter().cloned().chain(std::iter::once(self.buf.clone())).collect()}
        let mut out = vec![self.buf.clone()];
        match &self.kind {
            LiteralKind::DrivePending {
                fallback_zh: Some(zh),
            } => out.push(zh.clone()),
            LiteralKind::Identifier {
                fallback_zh: Some(zh),
            } if self.buf.ends_with('_') && self.buf.bytes().filter(|&b| b == b'_').count() == 1 => {
                out.push(zh.clone());
            }
            _ => {}
        }
        out
    }

    pub fn frame(&self, english: bool, wide: bool) -> Frame {
        let choices = self.choices();
        let selected = self.selected.min(choices.len().saturating_sub(1));
        Frame {
            eaten: true,
            commit: String::new(),
            preedit: self.buf.clone(),
            caret: self.cursor as i32,
            choices,
            selected,
            page: 0,
            more: false,
            english,
            wide,
            emoji: false,
            mixed_edit: !self.mixed.is_empty(),
            commit_caret: None,
            serial: 0,
        }
    }

    fn selected_text(&self) -> String {
        let choices = self.choices();
        choices
            .get(self.selected)
            .cloned()
            .unwrap_or_else(|| self.buf.clone())
    }

    fn insert_ascii(&mut self, c: char) {
        if self.buf.len() >= MAX_LITERAL_LEN {
            return;
        }
        self.buf.insert(self.cursor, c);
        self.cursor += 1;
        self.selected = 0;
    }

    fn check_revert_after_edit(&mut self) -> Option<LiteralAction> {
        if self.buf.is_empty() {
            return Some(LiteralAction::Commit(String::new()));
        }
        match &self.kind {
            LiteralKind::Url => {
                if !self.buf.contains(':')
                    && !self.buf.contains('.')
                    && self.buf.bytes().all(|b| b.is_ascii_alphabetic())
                {
                    return Some(LiteralAction::RevertToRime(std::mem::take(&mut self.buf)));
                }
            }
            LiteralKind::HostPort { from_slash } => {
                if !*from_slash
                    && !self.buf.contains(':')
                    && self.buf.bytes().all(|b| b.is_ascii_alphabetic())
                {
                    return Some(LiteralAction::RevertToRime(std::mem::take(&mut self.buf)));
                }
            }
            LiteralKind::DrivePending { .. } => {
                if !self.buf.contains(':') && self.buf.bytes().all(|b| b.is_ascii_alphabetic()) {
                    return Some(LiteralAction::RevertToRime(std::mem::take(&mut self.buf)));
                }
            }
            LiteralKind::DrivePath { fallback_zh } => {
                if self.buf.len() == 2
                    && self.buf.as_bytes()[0].is_ascii_alphabetic()
                    && self.buf.as_bytes()[1] == b':'
                {
                    self.kind = LiteralKind::DrivePending {
                        fallback_zh: fallback_zh.clone(),
                    };
                    self.selected = 0;
                } else if !self.buf.contains(':')
                    && self.buf.bytes().all(|b| b.is_ascii_alphabetic())
                {
                    return Some(LiteralAction::RevertToRime(std::mem::take(&mut self.buf)));
                }
            }
            LiteralKind::Identifier { .. } => {
                if !self.buf.contains('_')
                    && !self.buf.contains('-')
                    && self.buf.bytes().all(|b| b.is_ascii_alphabetic() || b==b'\'')
                {
                    return Some(LiteralAction::RevertToRime(std::mem::take(&mut self.buf)));
                }
            }
        }
        None
    }

    pub fn handle(&mut self, key: Key, mut punct: impl FnMut(char) -> String) -> LiteralAction {
        use Key::*;
        match key {
            Shift => LiteralAction::ToggleEnglish(std::mem::take(&mut self.buf)),
            Esc => LiteralAction::Commit(String::new()),
            Enter => LiteralAction::Commit(std::mem::take(&mut self.buf)),
            Space => LiteralAction::Commit(self.selected_text()),
            Pick(k) => {
                let choices = self.choices();
                if let Some(choice) = choices.get(k) {
                    LiteralAction::Commit(choice.clone())
                } else {
                    LiteralAction::Stay
                }
            }
            Up => {
                self.selected = self.selected.saturating_sub(1);
                LiteralAction::Stay
            }
            Down => {
                let max = self.choices().len().saturating_sub(1);
                self.selected = (self.selected + 1).min(max);
                LiteralAction::Stay
            }
            Left => {
                self.cursor = self.cursor.saturating_sub(1);
                LiteralAction::Stay
            }
            Right => {
                self.cursor = (self.cursor + 1).min(self.buf.len());
                LiteralAction::Stay
            }
            Home => {
                self.cursor = 0;
                LiteralAction::Stay
            }
            End => {
                self.cursor = self.buf.len();
                LiteralAction::Stay
            }
            Back => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                    self.buf.remove(self.cursor);
                    if let Some(act) = self.check_revert_after_edit() {
                        return act;
                    }
                }
                LiteralAction::Stay
            }
            Delete => {
                if self.cursor < self.buf.len() {
                    self.buf.remove(self.cursor);
                    if let Some(act) = self.check_revert_after_edit() {
                        return act;
                    }
                }
                LiteralAction::Stay
            }
            Char(c) | Numpad(c) => {
                let is_numpad = matches!(key, Numpad(_));
                match &mut self.kind {
                    LiteralKind::DrivePending { fallback_zh } => {
                        if matches!(c, '\\' | '/') {
                            let fb = fallback_zh.clone();
                            self.kind = LiteralKind::DrivePath { fallback_zh: fb };
                            self.insert_ascii(c);
                            LiteralAction::Stay
                        } else if !is_numpad && c == '1' && fallback_zh.is_some() {
                            LiteralAction::Commit(std::mem::take(&mut self.buf))
                        } else if !is_numpad && c == '2' && let Some(zh) = fallback_zh.clone() {
                            LiteralAction::Commit(zh)
                        } else if !is_numpad
                            && matches!(
                                c,
                                ',' | '.' | ';' | '!' | '?' | '(' | ')' | '[' | ']' | '<' | '>' | '"' | '\''
                            )
                        {
                            let mut text = self.selected_text();
                            text.push_str(&punct(c));
                            LiteralAction::Commit(text)
                        } else if c.is_ascii_graphic() {
                            let fb = fallback_zh.clone();
                            self.kind = LiteralKind::DrivePath { fallback_zh: fb };
                            self.insert_ascii(c);
                            LiteralAction::Stay
                        } else {
                            let mut text = self.selected_text();
                            text.push(c);
                            LiteralAction::Commit(text)
                        }
                    }
                    LiteralKind::Identifier { fallback_zh } => {
                        if !is_numpad && !self.mixed.is_empty() && matches!(c,'1'..='9') {
                            return self.choices().get(c as usize-'1' as usize).cloned()
                                .map(LiteralAction::Commit).unwrap_or(LiteralAction::Stay);
                        }
                        if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') || (c=='\'' && self.buf.matches('\'').count()==1) {
                            *fallback_zh = None;
                            self.insert_ascii(c);
                            LiteralAction::Stay
                        } else {
                            let mut text = self.selected_text();
                            if is_numpad {
                                text.push(c);
                            } else {
                                text.push_str(&punct(c));
                            }
                            LiteralAction::Commit(text)
                        }
                    }
                    LiteralKind::Url | LiteralKind::DrivePath { .. } | LiteralKind::HostPort { .. } => {
                        if c.is_ascii_graphic() {
                            self.insert_ascii(c);
                            LiteralAction::Stay
                        } else {
                            let mut text = std::mem::take(&mut self.buf);
                            text.push(c);
                            LiteralAction::Commit(text)
                        }
                    }
                }
            }
            LiteralSlash | PathSlash => {
                self.insert_ascii('/');
                LiteralAction::Stay
            }
            _ => LiteralAction::Stay,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cn_punct(c: char) -> String {
        match c {
            '.' => "。".into(),
            ',' => "，".into(),
            ':' => "：".into(),
            '_' => "——".into(),
            _ => c.to_string(),
        }
    }

    #[test]
    fn enters_and_reverts_url_drive_localhost_and_identifier() {
        let mut s = LiteralSession::try_enter_from_composition("https", &Key::Char(':'), Some("合同"), cn_punct)
            .expect("https: enters url");
        assert_eq!(s.frame(false, false).preedit, "https:");
        match s.handle(Key::Back, cn_punct) {
            LiteralAction::RevertToRime(raw) => assert_eq!(raw, "https"),
            _ => panic!("expected revert"),
        }

        let mut www = LiteralSession::try_enter_from_composition("www", &Key::Char('.'), Some("万维网"), cn_punct)
            .expect("www. enters url");
        match www.handle(Key::Back, cn_punct) {
            LiteralAction::RevertToRime(raw) => assert_eq!(raw, "www"),
            _ => panic!("expected revert"),
        }

        let mut drive = LiteralSession::try_enter_from_composition("C", &Key::Char(':'), Some("成"), cn_punct)
            .expect("C: enters drive pending");
        assert_eq!(drive.frame(false, false).choices, vec!["C:", "成："]);
        assert!(matches!(drive.handle(Key::Char('\\'), cn_punct), LiteralAction::Stay));
        assert_eq!(drive.frame(false, false).preedit, r"C:\");
        assert!(matches!(drive.handle(Key::Back, cn_punct), LiteralAction::Stay));
        assert_eq!(drive.frame(false, false).preedit, "C:");
        match drive.handle(Key::Back, cn_punct) {
            LiteralAction::RevertToRime(raw) => assert_eq!(raw, "C"),
            _ => panic!("expected revert"),
        }

        let mut ident = LiteralSession::try_enter_from_composition("user", &Key::Char('_'), Some("微软"), cn_punct)
            .expect("user_ enters identifier");
        assert!(matches!(ident.handle(Key::Char('i'), cn_punct), LiteralAction::Stay));
        assert!(matches!(ident.handle(Key::Char('d'), cn_punct), LiteralAction::Stay));
        match ident.handle(Key::Char('.'), cn_punct) {
            LiteralAction::Commit(t) => assert_eq!(t, "user_id。"),
            _ => panic!("expected commit with Chinese period"),
        }
    }

    #[test]
    fn literal_candidate_injection_preserves_chinese_top_choice() {
        let chinese = vec!["提升".to_string(), "同时".to_string()];
        assert_eq!(should_inject_literal_candidate("ts", false, &chinese), Some(1));
        assert_eq!(should_inject_literal_candidate("nihao", false, &chinese), None);
        assert_eq!(should_inject_literal_candidate("useState", false, &[]), Some(0));
        assert_eq!(should_inject_literal_candidate("fooBar", false, &chinese), Some(0));
        assert_eq!(should_inject_literal_candidate("AIzhushou", true, &["AI助手".to_string()]), Some(1));
        assert_eq!(should_inject_literal_candidate("npm", false, &["npm".to_string()]), None);
    }

    #[test]
    fn ambiguous_table_is_sorted() {
        assert!(AMBIGUOUS_DEV_TOKENS.windows(2).all(|w| w[0] < w[1]));
    }
}
