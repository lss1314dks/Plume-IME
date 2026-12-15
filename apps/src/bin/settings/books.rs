use anyhow::{Result, ensure};
use pinyin::ToPinyin;
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use suyan_core::dictionaries::{self, Dictionary};

fn parse(line: &str) -> Option<(String, String)> {
    let mut fields = line.split('\t').map(str::trim);
    let mut word = fields.next()?;
    let mut code = fields.next().unwrap_or_default();
    if word.bytes().all(|b| b.is_ascii_alphabetic()) && !code.is_ascii() {
        std::mem::swap(&mut word, &mut code);
    }
    if word.is_empty() || word.len() >= 512 || word.chars().any(char::is_control) {
        return None;
    }
    let mut key = String::new();
    if code.is_empty() {
        for c in word.chars() {
            if c.is_ascii_alphabetic() {
                key.push(c.to_ascii_lowercase())
            } else if !c.is_whitespace() {
                key.push_str(c.to_pinyin()?.plain())
            }
        }
    } else {
        key = code.to_ascii_lowercase().replace([' ', '\''], "");
    }
    if key.is_empty() || key.len() > 180 || !key.bytes().all(|b| b.is_ascii_lowercase()) {
        return None;
    }
    Some((key, word.to_owned()))
}
fn read(path: &Path, dict: &mut Dictionary) -> Result<()> {
    ensure!(
        path.is_file()
            && path
                .extension()
                .is_some_and(|v| matches!(v.to_ascii_lowercase().to_str(), Some("tsv" | "txt"))),
        "请选择 TXT 或 TSV 文件"
    );
    ensure!(
        path.metadata()?.len() <= 16 * 1024 * 1024,
        "文件超过 16 MB，请拆分后导入"
    );
    let text =
        fs::read_to_string(path).map_err(|_| anyhow::anyhow!("读取失败，请检查文件权限和 UTF-8 编码"))?;
    let mut seen = HashSet::new();
    for l in text.trim_start_matches('\u{feff}').lines() {
        let l = l.trim();
        if l.starts_with('#') || l.is_empty() {
            continue;
        }
        if let Some(pair) = parse(l)
            && seen.insert(pair.clone())
        {
            dict.entries.push(pair);
        } else {
            dict.skipped += 1;
        }
    }
    ensure!(!dict.entries.is_empty(), "未找到有效词条，请检查格式");
    Ok(())
}
pub fn import(files: Vec<PathBuf>) -> Result<String> {
    let dir = dictionaries::directory();
    fs::create_dir_all(&dir)?;
    let mut count = 0;
    for (i, file) in files.iter().enumerate() {
        let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let mut dict = Dictionary {
            name: file
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            date: format!(
                "{:04}-{:02}-{:02} {:02}:{:02}",
                now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute
            ),
            ..Default::default()
        };
        if let Err(e) = read(file, &mut dict) {
            dict.error = e.to_string()
        } else {
            count += 1
        }
        let id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let tmp = dir.join(format!("{id}-{}-{i}.tmp", std::process::id()));
        let mut f = fs::File::create_new(&tmp)?;
        f.write_all(&serde_json::to_vec(&dict)?)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, tmp.with_extension("json"))?;
    }
    Ok(format!("成功导入 {count} / {} 个文件", files.len()))
}
pub fn export(path: PathBuf) -> Result<String> {
    let mut text = String::from("# 轻羽输入法 · 词条与拼音\r\n");
    let mut seen = HashSet::new();
    for (_, d) in dictionaries::load()? {
        for (code, word) in d.entries {
            if seen.insert((code.clone(), word.clone())) {
                text.push_str(&format!("{word}\t{code}\r\n"));
            }
        }
    }
    ensure!(!seen.is_empty(), "没有可导出的词条");
    fs::write(path, text)?;
    Ok(format!("已导出 {} 条", seen.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use suyan_core::Key;
    use suyan_engine::Engine;

    #[test]
    fn import_page_select_and_remove_sources() -> Result<()> {
        let root = std::env::temp_dir().join(format!(
            "plume-dict-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&root)?;
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../build/data");
        unsafe {
            std::env::set_var("SUYAN_HOME", &root);
            std::env::set_var("SUYAN_DATA", &data);
        }
        let a = root.join("one.tsv");
        let b = root.join("two.txt");
        fs::write(
            &a,
            "# Rime user dictionary export\n测试一\tshi\t2\n测试二\tshi\n测试三\tshi\n测试四\tshi\n测试五\tshi\n测试六\tshi\n测试六\tshi\n其他\t123",
        )?;
        fs::write(&b, "测试一\tshi\n轻羽输入法")?;
        import(vec![a.clone(), b.clone()])?;
        let rows = dictionaries::load()?;
        let (source, d) = rows.iter().find(|(_, d)| d.name == "one.tsv").unwrap();
        assert_eq!((d.entries.len(), d.skipped), (6, 2));
        let out = root.join("all.tsv");
        export(out.clone())?;
        let text = fs::read_to_string(out)?;
        assert_eq!(text.lines().count(), 8);
        assert!(text.contains("轻羽输入法\tqingyushurufa"));
        if data.join("build/suyan.prism.bin").exists() {
            let mut engine = Engine::open()?;
            engine.settings.page = 5;
            let open = |e: &Engine| {
                let mut s = e.session(false).unwrap();
                for ch in "shi".chars() {
                    s.input(Key::Char(ch));
                }
                s
            };
            let mut s = open(&engine);
            assert_eq!(s.frame.choices.len(), 5);
            assert!(s.frame.more);
            assert_eq!(s.input(Key::Next).choices[0], "测试六");
            assert_eq!(s.input(Key::Char('1')).commit, "测试六");
            fs::remove_file(source)?;
            engine.reload();
            let mut s = open(&engine);
            assert_eq!(s.frame.choices[0], "测试一");
            assert!(!s.frame.choices.contains(&"测试二".to_string()));
            let native = s.frame.choices[1].clone();
            assert_eq!(s.input(Key::Pick(1)).commit, native);
            fs::remove_file(&dictionaries::load()?[0].0)?;
            engine.reload();
            assert_eq!(open(&engine).frame.choices[0], native);
            assert!(a.exists() && b.exists());
        } else {
            ensure!(cfg!(debug_assertions), "Release tests require compiled Rime dictionaries");
            eprintln!("No compiled Rime dictionaries; only import/export verified");
        }
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
