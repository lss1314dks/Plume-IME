use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    fs,
    io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::home;

pub const MAX_MIXED_LEARNING_ENTRIES: usize = 2000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MixedLearningEntry {
    pub key: String,
    pub text: String,
    pub count: u32,
    pub updated_at: u64,
}

pub fn mixed_learning_path() -> PathBuf {
    home().join("mixed_learning.json")
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Normalize raw input into a stable lookup key by keeping ASCII letters, digits,
/// and underscores in lowercase (stripping apostrophe delimiters such as `jiancha'user_id'dezhi`).
pub fn normalize_learning_key(raw: &str) -> String {
    let mut key = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || b == b'_' {
            key.push(b.to_ascii_lowercase() as char);
        }
    }
    key
}

/// Determine whether a user-confirmed `(raw, text)` pair is eligible for mixed-input learning.
/// Strictly excludes URLs, file paths, IP:port strings, control characters, empty strings,
/// pure Chinese words, and unchanged lowercase-only ASCII words.
pub fn is_learnable_confirmation(raw: &str, text: &str) -> bool {
    if raw.is_empty() || text.is_empty() || raw.len() > 80 || text.len() > 128 {
        return false;
    }
    if raw.chars().any(char::is_control) || text.chars().any(char::is_control) {
        return false;
    }
    const FORBIDDEN: [char; 7] = [':', '/', '\\', '?', '&', '@', '='];
    if raw.contains(FORBIDDEN) || text.contains(FORBIDDEN) {
        return false;
    }
    let key = normalize_learning_key(raw);
    if key.len() < 2 {
        return false;
    }

    let has_ascii_alpha = text.bytes().any(|b| b.is_ascii_alphabetic());
    let has_non_ascii = !text.is_ascii();
    if has_ascii_alpha && has_non_ascii {
        return true;
    }

    if text.is_ascii() {
        if !(2..=64).contains(&text.len()) || !has_ascii_alpha {
            return false;
        }
        let has_upper = text.bytes().any(|b| b.is_ascii_uppercase());
        if !has_upper {
            return false;
        }
        if !text.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b' ')
        }) {
            return false;
        }
        if text.contains("  ") || text.starts_with(' ') || text.ends_with(' ') {
            return false;
        }
        return true;
    }

    false
}

pub fn sort_entries(items: &mut [MixedLearningEntry]) {
    items.sort_by(|a, b| {
        Reverse(a.count)
            .cmp(&Reverse(b.count))
            .then_with(|| Reverse(a.updated_at).cmp(&Reverse(b.updated_at)))
            .then_with(|| a.key.cmp(&b.key))
            .then_with(|| a.text.cmp(&b.text))
    });
}

pub fn load_mixed_learning_from(path: &Path) -> Vec<MixedLearningEntry> {
    let mut items: Vec<MixedLearningEntry> = fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    items.retain(|e| !e.key.is_empty() && !e.text.is_empty() && e.count > 0);
    sort_entries(&mut items);
    items
}

pub fn save_mixed_learning_to(path: &Path, items: &[MixedLearningEntry]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    let bytes = serde_json::to_vec(items).map_err(io::Error::other)?;
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}

pub fn delete_mixed_learning_at(path: &Path, key: &str, text: &str) -> io::Result<bool> {
    let mut items = load_mixed_learning_from(path);
    let before = items.len();
    items.retain(|e| !(e.key == key && e.text == text));
    if items.len() == before {
        return Ok(false);
    }
    save_mixed_learning_to(path, &items)?;
    Ok(true)
}

pub fn clear_mixed_learning_at(path: &Path) -> io::Result<()> {
    for p in [path.to_owned(), path.with_extension("tmp")] {
        match fs::remove_file(p) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

pub fn export_mixed_learning_tsv(path: &Path, items: &[MixedLearningEntry]) -> io::Result<usize> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut out = String::from("# 轻羽输入法混输学习记录（编码\t词条\t确认次数）\r\n");
    for item in items {
        out.push_str(&item.key);
        out.push('\t');
        out.push_str(&item.text);
        out.push('\t');
        out.push_str(&item.count.to_string());
        out.push_str("\r\n");
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, out)?;
    fs::rename(&tmp, path)?;
    Ok(items.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_normalization_and_learnability_filters() {
        assert_eq!(
            normalize_learning_key("jiancha'user_id'dezhi"),
            "jianchauser_iddezhi"
        );
        assert_eq!(normalize_learning_key("MyCustomVar"), "mycustomvar");

        // Accepted: mixed Chinese + ASCII, and ASCII with uppercase casing
        assert!(is_learnable_confirmation(
            "jianchaRedisdehuancunpeizhi",
            "检查Redis的缓存配置"
        ));
        assert!(is_learnable_confirmation("MyCustomVar", "MyCustomVar"));
        assert!(is_learnable_confirmation("nextjs", "Next.js"));
        assert!(is_learnable_confirmation("vscode", "VS Code"));

        // Rejected: empty, pure Chinese, unchanged lowercase ASCII, URLs, paths, IP:port
        assert!(!is_learnable_confirmation("", ""));
        assert!(!is_learnable_confirmation("nihao", "你好"));
        assert!(!is_learnable_confirmation("cargo", "cargo"));
        assert!(!is_learnable_confirmation("https://example.com", "https://example.com"));
        assert!(!is_learnable_confirmation(r"C:\Users\dev\a.rs", r"C:\Users\dev\a.rs"));
        assert!(!is_learnable_confirmation("127.0.0.1:8080", "127.0.0.1:8080"));
        assert!(!is_learnable_confirmation("a\nb", "A\nB"));
    }

    #[test]
    fn persistence_delete_clear_and_export_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "suyan-mixed-learning-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let json = dir.join("mixed_learning.json");
        let tsv = dir.join("export.tsv");

        let entries = vec![
            MixedLearningEntry {
                key: "myvar".into(),
                text: "MyVar".into(),
                count: 1,
                updated_at: 10,
            },
            MixedLearningEntry {
                key: "jiancharedis".into(),
                text: "检查Redis".into(),
                count: 3,
                updated_at: 20,
            },
        ];
        save_mixed_learning_to(&json, &entries).unwrap();
        let loaded = load_mixed_learning_from(&json);
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].text, "检查Redis");
        assert_eq!(loaded[1].text, "MyVar");

        let n = export_mixed_learning_tsv(&tsv, &loaded).unwrap();
        assert_eq!(n, 2);
        let text = fs::read_to_string(&tsv).unwrap();
        assert!(text.contains("jiancharedis\t检查Redis\t3"));
        assert!(text.contains("myvar\tMyVar\t1"));

        assert!(delete_mixed_learning_at(&json, "myvar", "MyVar").unwrap());
        assert!(!delete_mixed_learning_at(&json, "myvar", "MyVar").unwrap());
        assert_eq!(load_mixed_learning_from(&json).len(), 1);

        clear_mixed_learning_at(&json).unwrap();
        assert!(load_mixed_learning_from(&json).is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
