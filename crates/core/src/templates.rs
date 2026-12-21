use std::borrow::Cow;

use crate::app_rules::{app_basename, normalize_app_key};

pub const MAX_PHRASE_BYTES: usize = 4096;
pub const MAX_CLIPBOARD_BYTES: usize = 4096;

/// Returns `true` for slash-triggered template codes such as `/bug`, `/pr-note`, `/api_v2`.
pub fn is_slash_code(code: &str) -> bool {
    let bytes = code.as_bytes();
    if bytes.len() < 2 || bytes.len() > 64 || bytes[0] != b'/' {
        return false;
    }
    if !bytes[1].is_ascii_alphabetic() {
        return false;
    }
    bytes[2..]
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || matches!(*b, b'_' | b'-'))
}

/// Returns `true` for legacy alphabetic shortcodes (1..=180 bytes) or slash template codes.
pub fn is_valid_phrase_code(code: &str) -> bool {
    (!code.is_empty() && code.len() <= 180 && code.bytes().all(|b| b.is_ascii_alphabetic()))
        || is_slash_code(code)
}

/// Normalizes CRLF and lone CR line endings to LF.
pub fn normalize_template_body(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(c);
        }
    }
    out
}

/// Encodes a phrase or multi-line template body for single-line TSV storage.
/// Legacy single-line entries (not starting with `ml:` and containing no newlines) are stored
/// verbatim so Windows paths like `C:\new\test` stay 100% backward-compatible.
pub fn encode_phrase_body(text: &str) -> String {
    let norm = normalize_template_body(text);
    if !norm.contains('\n') && !norm.contains('\t') && !norm.starts_with("ml:") {
        return norm;
    }
    let mut out = String::with_capacity(norm.len() + 8);
    out.push_str("ml:");
    for c in norm.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out
}

/// Decodes a TSV phrase body encoded with [`encode_phrase_body`].
/// Legacy lines without the `ml:` prefix are returned verbatim.
pub fn decode_phrase_body(raw: &str) -> String {
    let Some(rest) = raw.strip_prefix("ml:") else {
        return raw.to_owned();
    };
    let mut out = String::with_capacity(rest.len());
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Parses one line of `phrases.tsv` supporting both legacy single-line entries and `ml:`
/// multi-line templates as well as `/template` slash codes.
pub fn parse_phrase_entry(line: &str) -> Option<(String, String)> {
    let stripped = line
        .trim_start_matches('\u{feff}')
        .trim_end_matches(['\r', '\n'])
        .trim_start_matches([' ', '\t']);
    if stripped.is_empty() || stripped.starts_with('#') {
        return None;
    }
    let (code, rest) = stripped.split_once(char::is_whitespace)?;
    if !is_valid_phrase_code(code) {
        return None;
    }
    let raw_body = rest.trim_start_matches([' ', '\t']);
    let is_ml = raw_body.starts_with("ml:");
    let body_slice = if is_ml {
        raw_body
    } else {
        raw_body.trim_end_matches([' ', '\t'])
    };
    if body_slice.is_empty() {
        return None;
    }
    let decoded = if is_ml {
        decode_phrase_body(body_slice)
    } else {
        body_slice.to_owned()
    };
    if decoded.trim().is_empty() || decoded.len() >= MAX_PHRASE_BYTES || decoded.contains('\0') {
        return None;
    }
    Some((code.to_owned(), decoded))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TemplateNow {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
}

impl TemplateNow {
    #[cfg(windows)]
    pub fn local() -> Self {
        #[repr(C)]
        struct SystemTime {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            milliseconds: u16,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetLocalTime(lp_system_time: *mut SystemTime);
        }
        let mut st = SystemTime {
            year: 1970,
            month: 1,
            day_of_week: 0,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
            milliseconds: 0,
        };
        unsafe { GetLocalTime(&mut st) };
        Self {
            year: st.year,
            month: st.month as u8,
            day: st.day as u8,
            hour: st.hour as u8,
            minute: st.minute as u8,
        }
    }

    #[cfg(not(windows))]
    pub fn local() -> Self {
        Self {
            year: 1970,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
        }
    }

    pub fn date_string(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    pub fn time_string(self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    pub fn datetime_string(self) -> String {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute
        )
    }
}

pub fn has_template_features(text: &str) -> bool {
    text.contains('\n')
        || text.contains("{{date}}")
        || text.contains("{{time}}")
        || text.contains("{{datetime}}")
        || text.contains("{{year}}")
        || text.contains("{{cursor}}")
        || text.contains("{{clipboard}}")
}

pub fn uses_clipboard(text: &str) -> bool {
    text.contains("{{clipboard}}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpandedTemplate {
    pub text: String,
    pub caret: Option<i32>,
}

fn sanitize_clipboard(raw: &str) -> String {
    let norm = normalize_template_body(raw);
    let cleaned: Cow<'_, str> = if norm.contains('\0') {
        Cow::Owned(norm.replace('\0', ""))
    } else {
        Cow::Borrowed(norm.as_str())
    };
    if cleaned.len() <= MAX_CLIPBOARD_BYTES {
        return cleaned.into_owned();
    }
    let mut end = MAX_CLIPBOARD_BYTES;
    while !cleaned.is_char_boundary(end) {
        end -= 1;
    }
    cleaned[..end].to_owned()
}

/// Expands a template body with date/time variables, `{{cursor}}`, and lazy `{{clipboard}}`.
/// `read_clipboard` is invoked at most once and ONLY when `{{clipboard}}` appears in `raw`.
pub fn expand_template_with<F>(raw: &str, now: TemplateNow, read_clipboard: F) -> ExpandedTemplate
where
    F: FnOnce() -> Option<String>,
{
    let norm = normalize_template_body(raw);
    let mut out = String::with_capacity(norm.len() + 32);
    let mut caret: Option<i32> = None;
    let mut clip_reader = Some(read_clipboard);
    let mut clip_cache: Option<String> = None;
    let mut rest = norm.as_str();

    while let Some(idx) = rest.find("{{") {
        out.push_str(&rest[..idx]);
        let after = &rest[idx..];
        if let Some(tail) = after.strip_prefix("{{date}}") {
            out.push_str(&now.date_string());
            rest = tail;
        } else if let Some(tail) = after.strip_prefix("{{time}}") {
            out.push_str(&now.time_string());
            rest = tail;
        } else if let Some(tail) = after.strip_prefix("{{datetime}}") {
            out.push_str(&now.datetime_string());
            rest = tail;
        } else if let Some(tail) = after.strip_prefix("{{year}}") {
            out.push_str(&format!("{:04}", now.year));
            rest = tail;
        } else if let Some(tail) = after.strip_prefix("{{cursor}}") {
            if caret.is_none() {
                caret = Some(out.encode_utf16().count() as i32);
            }
            rest = tail;
        } else if let Some(tail) = after.strip_prefix("{{clipboard}}") {
            let value = match &clip_cache {
                Some(cached) => cached.as_str(),
                None => {
                    let loaded = clip_reader
                        .take()
                        .and_then(|f| f())
                        .map(|s| sanitize_clipboard(&s))
                        .unwrap_or_default();
                    clip_cache.insert(loaded).as_str()
                }
            };
            out.push_str(value);
            rest = tail;
        } else {
            out.push_str("{{");
            rest = &after[2..];
        }
    }
    out.push_str(rest);
    ExpandedTemplate { text: out, caret }
}

/// Builds a compact single-line preview for candidate bars. NEVER reads the clipboard.
pub fn preview_template(raw: &str, now: TemplateNow, max_chars: usize) -> String {
    let expanded = expand_template_with(raw, now, || Some("[剪贴板]".to_owned()));
    // Replace {{cursor}} with a subtle vertical bar while preserving clipboard placeholder.
    let with_cursor = if let Some(pos) = raw.find("{{cursor}}") {
        let prefix = expand_template_with(&raw[..pos], now, || Some("[剪贴板]".to_owned())).text;
        let suffix =
            expand_template_with(&raw[pos + "{{cursor}}".len()..], now, || Some("[剪贴板]".to_owned()))
                .text
                .replace("{{cursor}}", "");
        format!("{prefix}│{suffix}")
    } else {
        expanded.text
    };

    let mut single = String::with_capacity(with_cursor.len());
    let mut first_line = true;
    for line in with_cursor.split('\n') {
        let trimmed = line.trim();
        if !first_line {
            single.push_str(" ↵ ");
        }
        first_line = false;
        single.push_str(trimmed);
    }
    let single = single.trim();
    let count = single.chars().count();
    if count <= max_chars || max_chars == 0 {
        return single.to_owned();
    }
    let mut out: String = single.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Reads plain Unicode text from the Windows clipboard when explicitly triggered by the user.
#[cfg(windows)]
pub fn read_system_clipboard() -> Option<String> {
    use std::ffi::c_void;

    const CF_UNICODETEXT: u32 = 13;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(hwnd_new_owner: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn GetClipboardData(format: u32) -> *mut c_void;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalLock(hmem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(hmem: *mut c_void) -> i32;
    }

    struct ClipboardGuard;
    impl Drop for ClipboardGuard {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
            }
        }
    }
    struct LockGuard(*mut c_void);
    impl Drop for LockGuard {
        fn drop(&mut self) {
            unsafe {
                GlobalUnlock(self.0);
            }
        }
    }

    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let _clip = ClipboardGuard;
        let handle = GetClipboardData(CF_UNICODETEXT);
        if handle.is_null() {
            return None;
        }
        let ptr = GlobalLock(handle) as *const u16;
        if ptr.is_null() {
            return None;
        }
        let _lock = LockGuard(handle);
        let max_units = MAX_CLIPBOARD_BYTES * 2;
        let mut units = Vec::new();
        let mut offset = 0usize;
        while offset < max_units {
            let unit = *ptr.add(offset);
            if unit == 0 {
                break;
            }
            units.push(unit);
            offset += 1;
        }
        if units.is_empty() {
            return None;
        }
        Some(String::from_utf16_lossy(&units))
    }
}

#[cfg(not(windows))]
pub fn read_system_clipboard() -> Option<String> {
    None
}

/// Returns `true` for known terminal / shell hosts where slash template triggering must stay off.
pub fn is_terminal_app(app: &str) -> bool {
    let norm = normalize_app_key(app);
    if norm.is_empty() {
        return false;
    }
    let base = app_basename(&norm);
    let stem = base.strip_suffix(".exe").unwrap_or(base);
    matches!(
        stem,
        "windowsterminal"
            | "wt"
            | "cmd"
            | "powershell"
            | "pwsh"
            | "conhost"
            | "openconsole"
            | "mintty"
            | "alacritty"
            | "wezterm"
            | "wezterm-gui"
            | "kitty"
            | "hyper"
            | "tabby"
            | "fluentterminal"
            | "terminus"
            | "cmder"
            | "conemu"
            | "conemu64"
            | "conemuc"
            | "conemuc64"
            | "putty"
            | "mobaxterm"
            | "xshell"
            | "securecrt"
            | "git-bash"
            | "bash"
            | "sh"
            | "zsh"
            | "wsl"
            | "wslhost"
            | "ubuntu"
            | "debian"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn sample_now() -> TemplateNow {
        TemplateNow {
            year: 2026,
            month: 12,
            day: 21,
            hour: 9,
            minute: 5,
        }
    }

    #[test]
    fn code_validation_accepts_legacy_and_slash_codes() {
        assert!(is_valid_phrase_code("dz"));
        assert!(is_valid_phrase_code("AbC"));
        assert!(is_valid_phrase_code("/bug"));
        assert!(is_valid_phrase_code("/pr_note-2"));
        assert!(is_slash_code("/date"));

        assert!(!is_slash_code("dz"));
        assert!(!is_slash_code("/"));
        assert!(!is_slash_code("/1"));
        assert!(!is_valid_phrase_code("dz1"));
        assert!(!is_valid_phrase_code("/1abc"));
        assert!(!is_valid_phrase_code("/a/b"));
        assert!(!is_valid_phrase_code(&format!("/{}", "a".repeat(64))));
        assert!(is_valid_phrase_code(&format!("/{}", "a".repeat(63))));
    }

    #[test]
    fn tsv_codec_preserves_legacy_paths_and_roundtrips_multiline() {
        // Legacy single-line Windows path stays untouched
        let legacy = r"C:\new\test\path.txt";
        let encoded = encode_phrase_body(legacy);
        assert_eq!(encoded, legacy);
        assert_eq!(
            parse_phrase_entry(&format!("path\t{encoded}")),
            Some(("path".into(), legacy.into()))
        );

        // Multi-line body roundtrips losslessly including backslashes & tabs
        let body = "标题：{{date}}\r\n\t路径：C:\\new\\app\n说明：{{cursor}}";
        let enc = encode_phrase_body(body);
        assert!(enc.starts_with("ml:"));
        assert!(!enc.contains('\n') && !enc.contains('\t'));
        let parsed = parse_phrase_entry(&format!("/bug\t{enc}")).unwrap();
        assert_eq!(parsed.0, "/bug");
        assert_eq!(parsed.1, "标题：{{date}}\n\t路径：C:\\new\\app\n说明：{{cursor}}");

        // Body starting with literal "ml:" roundtrips without losing prefix
        let prefixed = "ml:literal-value";
        let enc_prefixed = encode_phrase_body(prefixed);
        assert_eq!(enc_prefixed, "ml:ml:literal-value");
        assert_eq!(
            parse_phrase_entry(&format!("m\t{enc_prefixed}")),
            Some(("m".into(), prefixed.into()))
        );

        // Comments, blanks, NUL, and oversize entries rejected
        assert_eq!(parse_phrase_entry("# comment"), None);
        assert_eq!(parse_phrase_entry("/bug\t"), None);
        assert_eq!(parse_phrase_entry("/bug\ta\0b"), None);
        assert_eq!(parse_phrase_entry(&format!("/bug\t{}", "x".repeat(MAX_PHRASE_BYTES))), None);
    }

    #[test]
    fn template_expansion_handles_vars_utf16_caret_and_lazy_clipboard() {
        let now = sample_now();
        let called = Cell::new(0usize);

        // Without {{clipboard}}, reader MUST NOT be called
        let res = expand_template_with(
            "日期：{{date}} {{time}}\n完整：{{datetime}} ({{year}})\n内容：{{cursor}}（待补）",
            now,
            || {
                called.set(called.get() + 1);
                Some("SHOULD_NOT_READ".into())
            },
        );
        assert_eq!(called.get(), 0);
        assert_eq!(
            res.text,
            "日期：2026-12-21 09:05\n完整：2026-12-21 09:05 (2026)\n内容：（待补）"
        );
        let expected_caret = "日期：2026-12-21 09:05\n完整：2026-12-21 09:05 (2026)\n内容："
            .encode_utf16()
            .count() as i32;
        assert_eq!(res.caret, Some(expected_caret));

        // With {{clipboard}} repeated twice, reader is called at most once
        let res2 = expand_template_with("A={{clipboard}}\nB={{clipboard}}", now, || {
            called.set(called.get() + 1);
            Some("hello\r\nworld\0!".into())
        });
        assert_eq!(called.get(), 1);
        assert_eq!(res2.text, "A=hello\nworld!\nB=hello\nworld!");
        assert_eq!(res2.caret, None);

        // Oversized clipboard is truncated safely
        let long = "中".repeat(2000); // 6000 bytes UTF-8
        let res3 = expand_template_with("{{clipboard}}", now, || Some(long));
        assert!(res3.text.len() <= MAX_CLIPBOARD_BYTES);
        assert!(!res3.text.is_empty());

        // Preview collapses lines, substitutes placeholders, and stays single-line
        let prev = preview_template("第一行 {{date}}\n第二行 {{clipboard}} {{cursor}}", now, 60);
        assert!(!prev.contains('\n'));
        assert_eq!(prev, "第一行 2026-12-21 ↵ 第二行 [剪贴板] │");
        let clipped = preview_template("这是一段非常非常长的模板预览文本用来验证省略号截断", now, 10);
        assert!(clipped.ends_with('…'));
        assert_eq!(clipped.chars().count(), 10);
    }

    #[test]
    fn terminal_app_detection_matches_common_shells() {
        for app in [
            r"C:\Program Files\WindowsApps\Microsoft.WindowsTerminal\WindowsTerminal.exe",
            "wt.exe",
            r"C:\Windows\System32\cmd.exe",
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
            "pwsh.exe",
            "Alacritty.exe",
            "wezterm-gui.exe",
            "git-bash.exe",
            "wsl.exe",
        ] {
            assert!(is_terminal_app(app), "expected terminal: {app}");
        }
        for app in [
            r"C:\Users\dev\AppData\Local\Programs\Microsoft VS Code\Code.exe",
            r"C:\Windows\notepad.exe",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            "wechat.exe",
            "",
        ] {
            assert!(!is_terminal_app(app), "expected non-terminal: {app}");
        }
    }
}
