use std::fs;
use suyan_core::home;
use windows::{
    Win32::{Foundation::*, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*},
    core::{HSTRING, PCWSTR},
};
pub fn icon(h: HWND) {
    unsafe {
        if let Ok(module) = GetModuleHandleW(None)
            && let Ok(icon) = LoadIconW(Some(module.into()), PCWSTR(1 as _))
        {
            for size in [0, 1] {
                SendMessageW(h, WM_SETICON, Some(WPARAM(size)), Some(LPARAM(icon.0 as _)));
            }
        }
    }
}
pub fn edit(h: HWND) -> anyhow::Result<bool> {
    let path = home().join("phrases.tsv");
    let text = if path.try_exists()? {
        fs::read_to_string(&path)?
    } else {
        String::new()
    };
    anyhow::ensure!(
        text.encode_utf16().count() < 30000 && !text.contains('\0'),
        "请使用文本编辑器编辑大型短语文件"
    );
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let legacy =
        "# 每行一个短语，编码与内容用 Tab 分隔。保存后点击设置里的「重新加载」。\n# dz\t我的常用地址\n";
    let mut value = text.strip_prefix(legacy).unwrap_or(&text).replace('\n', "\r\n");
    let result = unsafe {
        DialogBoxParamW(
            Some(GetModuleHandleW(None)?.into()),
            PCWSTR(101 as _),
            Some(h),
            Some(proc),
            LPARAM(&mut value as *mut String as isize),
        )
    };
    anyhow::ensure!(result >= 0, "无法打开短语编辑器");
    if result != 1 {
        return Ok(false);
    }
    fs::create_dir_all(home())?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, value)?;
    fs::rename(tmp, path)?;
    Ok(true)
}
fn validate(value: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut seen = std::collections::HashMap::new();
    for (i, line) in value.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            out.push_str(line);
        } else if let Some((key, text)) = suyan_core::parse_phrase(line) {
            if let Some(first) = seen.insert(key, i + 1) {
                return Err(format!("第 {} 行和第 {first} 行的简码「{key}」重复，请修改后再保存。", i + 1));
            }
            out.push_str(&format!("{key}\t{text}"));
        } else {
            return Err(format!("第 {} 行：请用空格或 Tab 分隔字母简码和短语。", i + 1));
        }
        out.push_str("\r\n");
    }
    Ok(out)
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> isize {
    unsafe {
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(h, GWLP_USERDATA, l.0);
            if SetDlgItemTextW(h, 102, &HSTRING::from((*(l.0 as *const String)).as_str())).is_err() {
                let _ = EndDialog(h, -1);
            }
            return 1;
        }
        if msg == WM_COMMAND {
            match w.0 & 0xffff {
                1 => {
                    let mut buf = vec![0u16; 32769];
                    let n = GetDlgItemTextW(h, 102, &mut buf) as usize;
                    let out = match validate(&String::from_utf16_lossy(&buf[..n])) {
                        Ok(out) => out,
                        Err(message) => {
                            MessageBoxW(
                                Some(h),
                                &HSTRING::from(message),
                                windows::core::w!("格式错误"),
                                MB_OK,
                            );
                            return 1;
                        }
                    };
                    *(GetWindowLongPtrW(h, GWLP_USERDATA) as *mut String) = out;
                    let _ = EndDialog(h, 1);
                    return 1;
                }
                2 => {
                    let _ = EndDialog(h, 0);
                    return 1;
                }
                _ => {}
            }
        }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::validate;

    #[test]
    fn duplicate_shortcut_points_to_both_lines() {
        let reason = validate("dz 第一条\n# 注释\n\ndz\t第二条").unwrap_err();
        assert!(reason.contains("第 4 行") && reason.contains("第 1 行") && reason.contains("dz"));
        assert_eq!(validate("dz 地址\n# dz 备用\nDz\t其他").unwrap(), "dz\t地址\r\n# dz 备用\r\nDz\t其他\r\n");
    }
}
