use super::*;
use windows::Win32::Graphics::Gdi::{BITMAP, DeleteObject, GetBitmapBits, GetObjectW};

// Confine virtual modifier state and translated messages to this test thread.
// No global keyboard injection, no OS-wide Num Lock or layout changes.
struct Keyboard([u8; 256]);
impl Drop for Keyboard {
    fn drop(&mut self) {
        unsafe {
            let _ = SetKeyboardState(&self.0);
        }
    }
}

unsafe fn stroke(
    keys: &ITfKeystrokeMgr,
    input: HWND,
    vk: u32,
    modifier: u32,
) -> Result<(bool, bool)> {
    if GetFocus() != input || GetForegroundWindow() != GetAncestor(input, GA_ROOT) {
        return Err(Error::new(E_FAIL, "Test control lost focus"));
    }
    let mut old = Keyboard([0; 256]);
    GetKeyboardState(&mut old.0)?;
    let mut state = old.0;
    state[VK_NUMLOCK.0 as usize] = 1;
    if modifier != 0 {
        state[modifier as usize] = 0x80;
    }
    SetKeyboardState(&state)?;
    let w = WPARAM(vk as usize);
    let l = LPARAM((1 | MapVirtualKeyW(vk, MAPVK_VK_TO_VSC) << 16) as _);
    let test = keys.TestKeyDown(w, l)?.as_bool();
    let handled = test && keys.KeyDown(w, l)?.as_bool();
    if !handled && vk != 16 {
        // Windows must translate unclaimed keys itself. Don't insert the expected string.
        let msg = MSG {
            hwnd: input,
            message: WM_KEYDOWN,
            wParam: w,
            lParam: l,
            ..Default::default()
        };
        let _ = TranslateMessage(&msg);
    }
    drop(old);
    let up = LPARAM(l.0 | 0xc0000000u32 as isize);
    if keys.TestKeyUp(w, up)?.as_bool() {
        let _ = keys.KeyUp(w, up)?;
    }
    pump(24);
    Ok((test, handled))
}

unsafe fn icon(m: &ITfThreadMgr, mode: &str) -> Result<Vec<u8>> {
    let button = m
        .cast::<ITfLangBarItemMgr>()?
        .GetItem(&GUID_LBI_INPUTMODE)?
        .cast::<ITfLangBarItemButton>()?;
    let label = button.GetText()?.to_string();
    let h = button.GetIcon()?;
    let mut info = ICONINFO::default();
    let result = GetIconInfo(h, &mut info);
    let _ = DestroyIcon(h);
    result?;
    let mut bm = BITMAP::default();
    GetObjectW(
        info.hbmColor.into(),
        size_of::<BITMAP>() as i32,
        Some(std::ptr::from_mut(&mut bm).cast()),
    );
    let mut pixels = vec![0u8; (bm.bmWidthBytes * bm.bmHeight) as usize];
    let n = GetBitmapBits(
        info.hbmColor,
        pixels.len() as i32,
        pixels.as_mut_ptr().cast(),
    );
    let _ = DeleteObject(info.hbmMask.into());
    let _ = DeleteObject(info.hbmColor.into());
    let blue = pixels
        .chunks_exact(4)
        .filter(|p| p[3] > 128 && p[0] > p[1] && p[1] > p[2])
        .count();
    let clear = pixels.chunks_exact(4).filter(|p| p[3] == 0).count();
    println!(
        "mode={label} size={}x{} blue={blue} transparent={clear}",
        bm.bmWidth, bm.bmHeight
    );
    if label != mode || n <= 0 || blue < 12 || clear < 12 || bm.bmWidth != bm.bmHeight {
        return Err(Error::new(E_FAIL, "Unexpected mode or icon"));
    }
    Ok(pixels)
}

unsafe fn check(
    keys: &ITfKeystrokeMgr,
    input: HWND,
    name: &str,
    events: &[(u32, u32)],
    expected: &str,
    claimed: bool,
) -> Result<bool> {
    SetWindowTextW(input, w!(""))?;
    pump(20);
    let mut ok = true;
    for &(vk, mod_key) in events {
        let (test, eaten) = stroke(keys, input, vk, mod_key)?;
        if test != claimed || eaten != claimed {
            println!("vk={vk} test={test} handled={eaten} expected={claimed}");
            ok = false;
        }
    }
    let field = contents(input);
    ok &= field == expected;
    println!("case {name} => {field:?}, matches={ok}");
    Ok(ok)
}

pub(super) unsafe fn run(m: &ITfThreadMgr, keys: &ITfKeystrokeMgr, input: HWND) -> Result<bool> {
    let mut ok = true;
    let row: Vec<_> = (48..=57).map(|v| (v, 0)).collect();
    let pad: Vec<_> = (96..=105).map(|v| (v, 0)).collect();
    ok &= check(keys, input, "row digits", &row, "0123456789", false)?;
    ok &= check(keys, input, "numpad digits", &pad, "0123456789", false)?;
    ok &= check(
        keys,
        input,
        "numpad arithmetic",
        &[
            (97, 0),
            (110, 0),
            (101, 0),
            (107, 0),
            (98, 0),
            (109, 0),
            (99, 0),
            (106, 0),
            (100, 0),
            (111, 0),
            (101, 0),
        ],
        "1.5+2-3*4/5",
        false,
    )?;
    ok &= check(
        keys,
        input,
        "numpad selection",
        &[(78, 0), (72, 0), (97, 0)],
        "你好",
        true,
    )?;
    ok &= check(
        keys,
        input,
        "row selection",
        &[(78, 0), (72, 0), (49, 0)],
        "你好",
        true,
    )?;
    ok &= check(
        keys,
        input,
        "numpad decimal during composition",
        &[(78, 0), (72, 0), (110, 0)],
        "你好.",
        true,
    )?;
    let marks = [
        (188, 0),
        (190, 0),
        (49, 16),
        (191, 16),
        (186, 0),
        (186, 16),
        (57, 16),
        (48, 16),
        (219, 0),
        (221, 0),
        (222, 16),
        (222, 16),
        (222, 0),
        (222, 0),
    ];
    ok &= check(
        keys,
        input,
        "Chinese punctuation",
        &marks,
        "，。！？；：（）【】“”‘’",
        true,
    )?;
    ok &= check(
        keys,
        input,
        "punctuation commits candidate",
        &[(78, 0), (72, 0), (188, 0)],
        "你好，",
        true,
    )?;
    SetWindowTextW(input, w!(""))?;
    for (vk, modifier) in [
        (51, 0),
        (190, 0),
        (49, 0),
        (52, 0),
        (188, 0),
        (97, 0),
        (98, 0),
        (186, 16),
        (99, 0),
        (96, 0),
    ] {
        stroke(keys, input, vk, modifier)?;
    }
    let field = contents(input);
    println!(
        "case mixed numbers => {field:?}, matches={}",
        field == "3.14，12:30"
    );
    ok &= field == "3.14，12:30";
    // Reposition in existing text to distinguish document context from key history.
    SetWindowTextW(input, w!("314"))?;
    SendMessageW(input, 0x00B1, Some(WPARAM(1)), Some(LPARAM(1)));
    pump(30);
    stroke(keys, input, 190, 0)?;
    let field = contents(input);
    println!(
        "case insert decimal => {field:?}, matches={}",
        field == "3.14"
    );
    ok &= field == "3.14";
    stroke(keys, input, 190, 17)?;
    ok &= check(
        keys,
        input,
        "Chinese with ASCII punctuation",
        &marks,
        ",.!?;:()[]\"\"''",
        true,
    )?;
    stroke(keys, input, 190, 17)?;
    let zh = icon(m, "中")?;
    stroke(keys, input, 16, 16)?;
    let en = icon(m, "英");
    let english = check(
        keys,
        input,
        "English punctuation",
        &marks,
        ",.!?;:()[]\"\"''",
        false,
    );
    stroke(keys, input, 16, 16)?;
    let back = icon(m, "中")?;
    ok &= english? && zh != en? && zh == back;

    // M1 literal protection & punctuation / emoji / revert checks in RichEdit host
    let type_text = |text: &str, end_vk: Option<u32>| -> Result<String> {
        SetWindowTextW(input, w!(""))?;
        pump(20);
        for c in text.chars() {
            let (vk, mod_key) = match c {
                'a'..='z' => ((c as u8 - b'a' + 65) as u32, 0),
                'A'..='Z' => ((c as u8) as u32, 16),
                '0'..='9' => ((c as u8) as u32, 0),
                ':' => (186, 16),
                '/' => (191, 0),
                '\\' => (220, 0),
                '.' => (190, 0),
                '?' => (191, 16),
                '=' => (187, 0),
                '&' => (55, 16),
                '_' => (189, 16),
                '-' => (189, 0),
                _ => return Err(Error::new(E_FAIL, "Unsupported test char")),
            };
            stroke(keys, input, vk, mod_key)?;
        }
        if let Some(vk) = end_vk {
            stroke(keys, input, vk, 0)?;
        }
        Ok(contents(input))
    };

    for (name, text, end_vk, expected) in [
        ("m1 url", "https://example.com/v1?a=1&b=2", Some(13), "https://example.com/v1?a=1&b=2"),
        ("m1 drive path", r"C:\Users\dev\app_1.rs", Some(13), r"C:\Users\dev\app_1.rs"),
        ("m1 ip port", "127.0.0.1:8080", None, "127.0.0.1:8080"),
        ("m1 ip port path", "127.0.0.1:8080/api/v1", Some(13), "127.0.0.1:8080/api/v1"),
        ("m1 identifier period", "user_id.", None, "user_id。"),
        ("m1 chinese period", "nihao.", None, "你好。"),
        ("m1 double colon emoji bypass", "::", None, "："),
    ] {
        let got = type_text(text, end_vk)?;
        let matches = got == expected;
        println!("case {name} => {got:?}, matches={matches}");
        ok &= matches;
    }

    // M1 backspace revert: https: -> Back -> Esc leaves empty field (zero stray commit)
    SetWindowTextW(input, w!(""))?;
    pump(20);
    for (vk, mkey) in [(72, 0), (84, 0), (84, 0), (80, 0), (83, 0), (186, 16), (8, 0), (27, 0)] {
        stroke(keys, input, vk, mkey)?;
    }
    let rev = contents(input);
    println!("case m1 backspace revert => {rev:?}, matches={}", rev.is_empty());
    ok &= rev.is_empty();

    println!("status and numeric input: {ok}");
    Ok(ok)
}
