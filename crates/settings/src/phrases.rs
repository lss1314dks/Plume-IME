use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};
use suyan_core::home;

pub const MAX_UTF16_LEN: usize = 30_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhraseItem {
    pub code: String,
    pub text: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhrasesPayload {
    pub items: Vec<PhraseItem>,
    pub too_large: bool,
    pub path: String,
    pub error: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidationError {
    pub message: String,
    pub conflict_rows: Vec<usize>,
}

pub fn phrases_path() -> PathBuf {
    home().join("phrases.tsv")
}

pub fn count() -> usize {
    count_at(&phrases_path())
}

pub fn count_at(path: &Path) -> usize {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(suyan_core::parse_phrase_entry)
        .count()
}

pub fn is_within_editor_limit(text: &str) -> bool {
    text.encode_utf16().count() < MAX_UTF16_LEN && !text.contains('\0')
}

pub fn load() -> PhrasesPayload {
    load_at(&phrases_path())
}

pub fn load_at(path: &Path) -> PhrasesPayload {
    let path_str = path.display().to_string();
    match path.try_exists() {
        Ok(false) => {
            return PhrasesPayload {
                items: Vec::new(),
                too_large: false,
                path: path_str,
                error: String::new(),
            };
        }
        Err(e) => {
            return PhrasesPayload {
                items: Vec::new(),
                too_large: false,
                path: path_str,
                error: format!("无法访问短语文件：{e}"),
            };
        }
        Ok(true) => {}
    }

    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            return PhrasesPayload {
                items: Vec::new(),
                too_large: false,
                path: path_str,
                error: format!("读取短语文件失败：{e}"),
            };
        }
    };

    if !is_within_editor_limit(&text) {
        return PhrasesPayload {
            items: Vec::new(),
            too_large: true,
            path: path_str,
            error: String::new(),
        };
    }

    let items = parse_items(&text);
    PhrasesPayload {
        items,
        too_large: false,
        path: path_str,
        error: String::new(),
    }
}

pub fn parse_items(text: &str) -> Vec<PhraseItem> {
    let mut items = Vec::new();
    for raw in text.trim_start_matches('\u{feff}').lines() {
        let line = raw.trim_start_matches([' ', '\t']).trim_end_matches(['\r', '\n']);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((code, body)) = suyan_core::parse_phrase_entry(line) {
            items.push(PhraseItem { code, text: body });
        } else if let Some((code, body)) = line.split_once(char::is_whitespace) {
            let trimmed_body = body.trim_start_matches([' ', '\t']);
            let decoded = if trimmed_body.starts_with("ml:") {
                suyan_core::decode_phrase_body(trimmed_body)
            } else {
                trimmed_body.trim_end_matches([' ', '\t']).to_owned()
            };
            items.push(PhraseItem {
                code: code.trim().to_owned(),
                text: decoded,
            });
        } else {
            items.push(PhraseItem {
                code: line.trim().to_owned(),
                text: String::new(),
            });
        }
    }
    items
}

pub fn validate_items(items: &[PhraseItem]) -> Result<Vec<(String, String)>, ValidationError> {
    let mut out = Vec::with_capacity(items.len());
    let mut seen: HashMap<String, usize> = HashMap::new();

    for (idx, item) in items.iter().enumerate() {
        let code = item.code.trim();
        let raw_norm = suyan_core::normalize_template_body(&item.text);
        let is_multiline = raw_norm.contains('\n');
        let text = if is_multiline {
            raw_norm.trim_end_matches('\n').to_owned()
        } else {
            raw_norm.trim().to_owned()
        };

        if code.is_empty() && text.trim().is_empty() {
            continue;
        }
        if code.is_empty() {
            return Err(ValidationError {
                message: format!("第 {} 行：请填写字母简码或 /模板简码。", idx + 1),
                conflict_rows: vec![idx],
            });
        }
        if text.trim().is_empty() {
            return Err(ValidationError {
                message: format!("第 {} 行：请填写短语或模板内容。", idx + 1),
                conflict_rows: vec![idx],
            });
        }
        if !suyan_core::is_valid_phrase_code(code) {
            return Err(ValidationError {
                message: format!(
                    "第 {} 行：简码仅支持英文字母（≤180 字节）或 /开头的模板码（如 /bug，字母开头，仅含字母/数字/_/-，≤64 字节）。",
                    idx + 1
                ),
                conflict_rows: vec![idx],
            });
        }
        if text.contains('\0') {
            return Err(ValidationError {
                message: format!("第 {} 行：内容不能包含空字符。", idx + 1),
                conflict_rows: vec![idx],
            });
        }
        if text.len() >= suyan_core::MAX_PHRASE_BYTES {
            return Err(ValidationError {
                message: format!(
                    "第 {} 行：内容须小于 {} 字节。",
                    idx + 1,
                    suyan_core::MAX_PHRASE_BYTES
                ),
                conflict_rows: vec![idx],
            });
        }
        let encoded = suyan_core::encode_phrase_body(&text);
        let line = format!("{code}\t{encoded}");
        if suyan_core::parse_phrase_entry(&line).as_ref() != Some(&(code.to_owned(), text.clone())) {
            return Err(ValidationError {
                message: format!("第 {} 行：简码或模板格式无效。", idx + 1),
                conflict_rows: vec![idx],
            });
        }
        if let Some(&first_idx) = seen.get(code) {
            return Err(ValidationError {
                message: format!(
                    "第 {} 行和第 {} 行的简码「{code}」重复，请修改后再保存。",
                    first_idx + 1,
                    idx + 1
                ),
                conflict_rows: vec![first_idx, idx],
            });
        }
        seen.insert(code.to_owned(), idx);
        out.push((code.to_owned(), encoded));
    }

    Ok(out)
}

pub fn format_with_preserved_comments(existing: Option<&str>, entries: &[(String, String)]) -> String {
    let mut out = String::new();
    if let Some(prev) = existing {
        for raw in prev.trim_start_matches('\u{feff}').lines() {
            let trimmed = raw.trim();
            if trimmed.starts_with('#') {
                out.push_str(trimmed);
                out.push_str("\r\n");
            }
        }
    }
    for (code, text) in entries {
        out.push_str(code);
        out.push('\t');
        out.push_str(text);
        out.push_str("\r\n");
    }
    out
}

pub fn save(items: &[PhraseItem]) -> Result<usize, ValidationError> {
    save_at(&phrases_path(), items)
}

pub fn save_at(path: &Path, items: &[PhraseItem]) -> Result<usize, ValidationError> {
    let entries = validate_items(items)?;
    let existing = fs::read_to_string(path).ok();
    let content = format_with_preserved_comments(existing.as_deref(), &entries);

    if let Some(parent) = path.parent()
        && let Err(e) = fs::create_dir_all(parent)
    {
        return Err(ValidationError {
            message: format!("创建目录失败：{e}"),
            conflict_rows: vec![],
        });
    }

    let tmp = path.with_extension("tmp");
    if let Err(e) = fs::write(&tmp, content) {
        return Err(ValidationError {
            message: format!("写入临时文件失败：{e}"),
            conflict_rows: vec![],
        });
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(ValidationError {
            message: format!("保存短语文件失败：{e}"),
            conflict_rows: vec![],
        });
    }

    Ok(entries.len())
}

pub fn ensure_file_exists() -> std::io::Result<PathBuf> {
    let path = phrases_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if !path.try_exists()? {
        fs::write(
            &path,
            "# 每行一条，简码（或 /模板码）和内容用 Tab 或空格分隔；多行模板以 ml: 前缀转义换行。# 开头的行为注释。\r\n",
        )?;
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(code: &str, text: &str) -> PhraseItem {
        PhraseItem {
            code: code.to_owned(),
            text: text.to_owned(),
        }
    }

    #[test]
    fn duplicate_shortcut_returns_both_row_indices_and_case_sensitive() {
        let err = validate_items(&[
            item("dz", "第一条"),
            item("", ""),
            item("yx", "test@example.com"),
            item("dz", "第二条"),
        ])
        .unwrap_err();
        assert_eq!(err.conflict_rows, vec![0, 3]);
        assert!(err.message.contains("第 1 行"));
        assert!(err.message.contains("第 4 行"));
        assert!(err.message.contains("dz"));

        // Case-sensitive codes (matching legacy behavior)
        let ok = validate_items(&[item("dz", "地址"), item("Dz", "其他")]).unwrap();
        assert_eq!(
            ok,
            vec![
                ("dz".to_owned(), "地址".to_owned()),
                ("Dz".to_owned(), "其他".to_owned())
            ]
        );
    }

    #[test]
    fn validates_code_and_text_constraints() {
        assert_eq!(
            validate_items(&[item("dz1", "带数字")]).unwrap_err().conflict_rows,
            vec![0]
        );
        assert_eq!(
            validate_items(&[item(&"a".repeat(181), "太长")]).unwrap_err().conflict_rows,
            vec![0]
        );
        assert!(validate_items(&[item(&"a".repeat(180), "刚好")]).is_ok());

        assert!(validate_items(&[item("/bug", "问题：{{cursor}}\n日期：{{date}}")]).is_ok());
        assert_eq!(
            validate_items(&[item("/1bad", "无效斜杠码")]).unwrap_err().conflict_rows,
            vec![0]
        );

        assert_eq!(
            validate_items(&[item("dz", &"x".repeat(suyan_core::MAX_PHRASE_BYTES))])
                .unwrap_err()
                .conflict_rows,
            vec![0]
        );
        assert!(validate_items(&[item("dz", &"x".repeat(suyan_core::MAX_PHRASE_BYTES - 1))]).is_ok());

        assert_eq!(
            validate_items(&[item("dz", "非法\0字符")]).unwrap_err().conflict_rows,
            vec![0]
        );
        assert_eq!(
            validate_items(&[item("", "缺简码")]).unwrap_err().conflict_rows,
            vec![0]
        );
        assert_eq!(
            validate_items(&[item("dz", "")]).unwrap_err().conflict_rows,
            vec![0]
        );
    }

    #[test]
    fn save_preserves_hash_comments_legacy_paths_and_multiline_templates() {
        let dir = std::env::temp_dir().join(format!(
            "suyan-phrases-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("phrases.tsv");
        fs::write(
            &file,
            "\u{feff}# 顶部注释\r\ndz\t旧地址\r\n# 中间注释\r\nwinp\tC:\\new\\path.txt\r\n",
        )
        .unwrap();

        let loaded = load_at(&file);
        assert!(!loaded.too_large);
        assert!(loaded.error.is_empty());
        assert_eq!(
            loaded.items,
            vec![
                item("dz", "旧地址"),
                item("winp", r"C:\new\path.txt"),
            ]
        );

        let count = save_at(
            &file,
            &[
                item("dz", "新地址"),
                item("", ""),
                item("winp", r"C:\new\path.txt"),
                item("/bug", "标题：{{cursor}}\r\n日期：{{date}}"),
            ],
        )
        .unwrap();
        assert_eq!(count, 3);

        let saved = fs::read_to_string(&file).unwrap();
        assert_eq!(
            saved,
            "# 顶部注释\r\n# 中间注释\r\ndz\t新地址\r\nwinp\tC:\\new\\path.txt\r\n/bug\tml:标题：{{cursor}}\\n日期：{{date}}\r\n"
        );
        assert_eq!(count_at(&file), 3);

        let reloaded = load_at(&file);
        assert_eq!(reloaded.items[2], item("/bug", "标题：{{cursor}}\n日期：{{date}}"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn detects_large_or_nul_files() {
        let dir = std::env::temp_dir().join(format!(
            "suyan-phrases-large-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("phrases.tsv");
        fs::write(&file, "a".repeat(MAX_UTF16_LEN)).unwrap();
        let loaded = load_at(&file);
        assert!(loaded.too_large);
        assert!(loaded.items.is_empty());
        assert!(loaded.error.is_empty());

        fs::write(&file, "dz\t测试\0非法").unwrap();
        let loaded_nul = load_at(&file);
        assert!(loaded_nul.too_large);

        let _ = fs::remove_dir_all(&dir);
    }
}
