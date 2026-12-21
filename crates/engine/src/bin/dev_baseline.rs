use anyhow::{Context, Result, ensure};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    time::Instant,
};
use suyan_core::*;
use suyan_engine::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Profile {
    Default,
    Offline,
}

impl Profile {
    fn as_str(self) -> &'static str {
        match self {
            Profile::Default => "default",
            Profile::Offline => "offline",
        }
    }
}

#[derive(Default, Clone)]
struct CaseResult {
    suite: String,
    id: String,
    split: String,
    category: String,
    expected: String,
    actual: String,
    exact_match: bool,
    direct_match: bool,
    first_hit: bool,
    total_keys: usize,
    manual_switches: usize,
    selections: usize,
    backspaces: usize,
    elapsed_us: u128,
    note: String,
}

#[derive(Default)]
struct SplitStats {
    total: usize,
    exact: usize,
    direct: usize,
    first_hits: usize,
    total_keys: usize,
    manual_switches: usize,
    selections: usize,
    backspaces: usize,
    elapsed_us: u128,
}

impl SplitStats {
    fn add(&mut self, r: &CaseResult) {
        self.total += 1;
        self.exact += usize::from(r.exact_match);
        self.direct += usize::from(r.direct_match);
        self.first_hits += usize::from(r.first_hit);
        self.total_keys += r.total_keys;
        self.manual_switches += r.manual_switches;
        self.selections += r.selections;
        self.backspaces += r.backspaces;
        self.elapsed_us += r.elapsed_us;
    }
}

fn char_physical_keys(c: char) -> usize {
    if c.is_ascii_uppercase()
        || matches!(
            c,
            '~' | '!' | '@' | '#' | '$' | '%' | '^' | '&' | '*' | '(' | ')' | '_' | '+' | '{'
                | '}' | '|' | ':' | '"' | '<' | '>' | '?'
        )
    {
        2
    } else {
        1
    }
}

fn feed_char(session: &mut Session, c: char, out: &mut String, keys: &mut usize) {
    *keys += char_physical_keys(c);
    let f = session.input(Key::Char(c));
    if !f.commit.is_empty() {
        out.push_str(&f.commit);
    } else if !f.eaten {
        out.push(c);
    }
}

fn feed_key(session: &mut Session, key: Key, out: &mut String, keys: &mut usize) -> Frame {
    *keys += 1;
    let f = session.input(key);
    if !f.commit.is_empty() {
        out.push_str(&f.commit);
    }
    f
}

/// Replay a Chinese sentence (possibly containing digits, ASCII punctuation, and time/decimal).
fn run_zh_sentence(
    session: &mut Session,
    expected: &str,
    raw_keys: &str,
) -> (String, bool, usize, usize, usize, usize, u128) {
    session.reset(false);
    let start = Instant::now();
    let mut out = String::new();
    let mut total_keys = 0usize;
    let mut selections = 0usize;
    let mut backspaces = 0usize;
    let mut manual_switches = 0usize;
    let mut all_first = true;

    // Split raw_keys into alternating pinyin runs and punctuation/digit runs.
    let chars: Vec<char> = raw_keys.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i].is_ascii_alphabetic() {
            let mut seg = String::new();
            while i < chars.len() && (chars[i].is_ascii_alphabetic() || chars[i] == '\'') {
                seg.push(chars[i]);
                i += 1;
            }
            for c in seg.chars() {
                feed_char(session, c, &mut out, &mut total_keys);
            }
            // If followed by non-digit punctuation that commits candidate directly, handle after matching.
            let next_punct = chars
                .get(i)
                .copied()
                .filter(|c| !c.is_ascii_digit() && !c.is_ascii_alphabetic());

            // Check if the remaining expected prefix matches a candidate on page 0..=4.
            let rem = expected.strip_prefix(&out).unwrap_or("");
            let matched = find_best_candidate(session, rem, &mut total_keys);
            match matched {
                Some((0, _text)) => {
                    if let Some(p) = next_punct {
                        feed_char(session, p, &mut out, &mut total_keys);
                        i += 1;
                    } else {
                        feed_key(session, Key::Space, &mut out, &mut total_keys);
                    }
                }
                Some((idx, _text)) => {
                    all_first = false;
                    selections += 1;
                    feed_key(session, Key::Pick(idx), &mut out, &mut total_keys);
                    // Finish remaining preedit if partial selection happened.
                    while !session.frame.preedit.is_empty() {
                        let rem2 = expected.strip_prefix(&out).unwrap_or("");
                        match find_best_candidate(session, rem2, &mut total_keys) {
                            Some((0, _)) => {
                                feed_key(session, Key::Space, &mut out, &mut total_keys);
                            }
                            Some((idx2, _)) => {
                                selections += 1;
                                feed_key(session, Key::Pick(idx2), &mut out, &mut total_keys);
                            }
                            None => {
                                // Commit top choice to avoid infinite loop.
                                feed_key(session, Key::Space, &mut out, &mut total_keys);
                            }
                        }
                    }
                    if let Some(p) = next_punct {
                        feed_char(session, p, &mut out, &mut total_keys);
                        i += 1;
                    }
                }
                None => {
                    all_first = false;
                    // Fallback: commit whatever top choice is, count mismatch recovery if needed.
                    if let Some(p) = next_punct {
                        feed_char(session, p, &mut out, &mut total_keys);
                        i += 1;
                    } else {
                        feed_key(session, Key::Space, &mut out, &mut total_keys);
                    }
                    if !expected.starts_with(&out) {
                        // Simulate canceling & re-typing fallback stats without fabricating output.
                        backspaces += 1;
                    }
                }
            }
        } else {
            let c = chars[i];
            feed_char(session, c, &mut out, &mut total_keys);
            i += 1;
        }
    }
    if !session.frame.preedit.is_empty() {
        feed_key(session, Key::Space, &mut out, &mut total_keys);
    }
    let elapsed_us = start.elapsed().as_micros();
    let _ = &mut manual_switches;
    (
        out,
        all_first,
        total_keys,
        manual_switches,
        selections,
        backspaces,
        elapsed_us,
    )
}

fn find_best_candidate(session: &mut Session, rem: &str, keys: &mut usize) -> Option<(usize, String)> {
    if rem.is_empty() {
        return session.frame.choices.first().cloned().map(|t| (0, t));
    }
    for page in 0..=4 {
        if page > 0 {
            if !session.frame.more {
                break;
            }
            *keys += 1;
            session.input(Key::Next);
        }
        // Prefer exact prefix match of longest length.
        let mut best: Option<(usize, usize, String)> = None;
        for (idx, choice) in session.frame.choices.iter().enumerate() {
            if !choice.is_empty() && rem.starts_with(choice.as_str()) {
                let len = choice.len();
                if best.as_ref().is_none_or(|(_, blen, _)| len > *blen) {
                    best = Some((idx, len, choice.clone()));
                }
            }
        }
        if let Some((idx, _, text)) = best {
            return Some((idx, text));
        }
    }
    None
}

// Count the entire failed attempt and Esc before retrying the M1 workflow.
// Non-alphabetic identifiers still need the original M1 token workflow.
fn run_continuous(
    session: &mut Session, expected: &str, spec: &str, local: bool, edit: bool,
) -> (String, bool, bool, usize, usize, usize, usize, u128) {
    let tokens: Vec<_> = spec.split_ascii_whitespace().collect();
    let quoted = (local || edit) && tokens.iter().filter(|s| s.contains('_')).count()==1
        && tokens.iter().all(|s|s.bytes().all(|b|b.is_ascii_alphabetic() || b==b'_'));
    let raw = if quoted {
        tokens.iter().map(|s|if s.contains('_'){format!("'{s}'")}else{s.to_string()}).collect::<String>()
    } else { spec.replace(' ', "") };
    if !quoted && !raw.bytes().all(|b| b.is_ascii_alphabetic()) {
        let (actual, _, _, keys, switches, picks, backs, us) =
            run_mixed_sentence(session, expected, spec);
        return (actual, false, false, keys, switches, picks, backs, us);
    }
    session.reset(false);
    let start = Instant::now();
    let mut out = String::new();
    let mut keys = 0;
    let mut prefix = None;
    let last = tokens.last().copied().unwrap_or("");
    for (i,c) in raw.char_indices() {
        // Remember a visible complete mixed prefix, not a predicted ideal split.
        if local && !quoted && i>last.len() && i+last.len()==raw.len()
            && last.bytes().all(|b|b.is_ascii_lowercase()) && out.is_empty() {
            prefix=session.frame.choices.iter().find(|v|expected.starts_with(v.as_str())
                && v.ends_with(|c:char|c.is_ascii_alphabetic()) && !v.is_ascii()).cloned();
        }
        feed_char(session, c, &mut out, &mut keys);
    }
    let Some(idx) = session.frame.choices.iter().position(|v| v == expected) else {
        if out.is_empty() && !session.frame.preedit.is_empty() {
            let mut backs=0;
            let mut edits=0;
            if edit && session.frame.mixed_edit {
                feed_key(session,Key::NextTab,&mut out,&mut keys);
                let mut rest=expected;
                // English spans are preserved automatically. Only inspect visible
                // Chinese choices and pay for every page, pick and cancellation.
                while session.frame.mixed_edit && !rest.is_empty() && out.is_empty() {
                    rest=rest.trim_start_matches(|c:char|c.is_ascii());
                    if rest.is_empty(){break}
                    let Some((idx,text))=find_best_candidate(session,rest,&mut keys) else {break};
                    edits+=1;
                    feed_key(session,Key::Pick(idx),&mut out,&mut keys);
                    rest=&rest[text.len()..];
                }
                if !out.is_empty() {
                    return (out,false,false,keys,0,edits,0,start.elapsed().as_micros());
                }
                feed_key(session,Key::Esc,&mut out,&mut keys);
            }
            if let Some(visible)=prefix {
                for _ in last.bytes() {
                    feed_key(session,Key::Back,&mut out,&mut keys);
                    backs+=1;
                }
                if let Some(k)=session.frame.choices.iter().position(|v| v==&visible) {
                    feed_key(session,Key::Pick(k),&mut out,&mut keys);
                    if out!=visible || !session.frame.preedit.is_empty() {
                        return (out,false,false,keys,0,1,backs,start.elapsed().as_micros());
                    }
                    let (tail,_,_,retry,switches,picks,extra,_) =
                        run_mixed_sentence(session,&expected[out.len()..],last);
                    out.push_str(&tail);
                    return (out,false,false,keys+retry,switches,picks+1,backs+extra,start.elapsed().as_micros());
                }
            }
            feed_key(session, Key::Esc, &mut out, &mut keys);
            let (actual, _, _, retry, switches, picks, extra, _) =
                run_mixed_sentence(session, expected, spec);
            return (actual, false, false, keys + retry, switches, picks+edits, backs+extra, start.elapsed().as_micros());
        }
        return (out, false, false, keys, 0, 0, 0, start.elapsed().as_micros());
    };
    let key = if idx == 0 { Key::Space } else { Key::Pick(idx) };
    feed_key(session, key, &mut out, &mut keys);
    let hit = out == expected;
    (out, hit, hit && idx == 0, keys, 0, usize::from(idx != 0), 0, start.elapsed().as_micros())
}

fn run_mixed_sentence(
    session: &mut Session,
    expected: &str,
    spec: &str,
) -> (String, bool, bool, usize, usize, usize, usize, u128) {
    session.reset(false);
    let start = Instant::now();
    let mut out = String::new();
    let mut total_keys = 0usize;
    let mut manual_switches = 0usize;
    let mut selections = 0usize;
    let mut backspaces = 0usize;
    let mut direct_match = true;
    let mut first_hit = true;

    // Split spec by ASCII space tokens; tokens that appear verbatim in expected at current position
    // are English/dev tokens; other lowercase tokens are Chinese pinyin segments.
    let tokens: Vec<&str> = spec.split(' ').filter(|s| !s.is_empty()).collect();
    for (ti, tok) in tokens.iter().enumerate() {
        let rem = expected.strip_prefix(&out).unwrap_or("");
        // Preserve literal space if expected actually has a space here (e.g. "VS Code", "cargo test").
        if ti > 0 && rem.starts_with(' ') {
            feed_key(session, Key::Space, &mut out, &mut total_keys);
        }
        let rem = expected.strip_prefix(&out).unwrap_or("");
        let is_english_tok = rem.starts_with(tok);
        if is_english_tok {
            let before_len = out.len();
            for c in tok.chars() {
                feed_char(session, c, &mut out, &mut total_keys);
            }
            if !session.frame.preedit.is_empty() {
                // Check if candidate 0 matches exact token, else candidate k, else Enter commits raw.
                if session.frame.choices.first().map(String::as_str) == Some(*tok) {
                    feed_key(session, Key::Space, &mut out, &mut total_keys);
                } else if let Some(idx) = session.frame.choices.iter().position(|c| c == tok) {
                    first_hit = false;
                    selections += 1;
                    feed_key(session, Key::Pick(idx), &mut out, &mut total_keys);
                } else if session.frame.preedit == *tok || session.raw() == *tok {
                    first_hit = false;
                    feed_key(session, Key::Enter, &mut out, &mut total_keys);
                } else {
                    first_hit = false;
                    feed_key(session, Key::Enter, &mut out, &mut total_keys);
                }
            }
            let produced = &out[before_len..];
            if produced != *tok {
                // Recovery required: backspace wrong output, Shift to English, retype, Shift back.
                direct_match = false;
                first_hit = false;
                let wrong_chars = produced.chars().count();
                backspaces += wrong_chars;
                total_keys += wrong_chars;
                out.truncate(before_len);

                // Shift -> English
                manual_switches += 1;
                feed_key(session, Key::Shift, &mut out, &mut total_keys);
                for c in tok.chars() {
                    feed_char(session, c, &mut out, &mut total_keys);
                }
                // Shift -> back to Chinese
                manual_switches += 1;
                feed_key(session, Key::Shift, &mut out, &mut total_keys);
            }
        } else {
            // Chinese pinyin segment
            for c in tok.chars() {
                feed_char(session, c, &mut out, &mut total_keys);
            }
            while !session.frame.preedit.is_empty() {
                let rem_zh = expected.strip_prefix(&out).unwrap_or("");
                match find_best_candidate(session, rem_zh, &mut total_keys) {
                    Some((0, _)) => {
                        feed_key(session, Key::Space, &mut out, &mut total_keys);
                    }
                    Some((idx, _)) => {
                        first_hit = false;
                        selections += 1;
                        feed_key(session, Key::Pick(idx), &mut out, &mut total_keys);
                    }
                    None => {
                        first_hit = false;
                        feed_key(session, Key::Space, &mut out, &mut total_keys);
                    }
                }
            }
        }
    }

    let elapsed_us = start.elapsed().as_micros();
    (
        out,
        direct_match,
        first_hit,
        total_keys,
        manual_switches,
        selections,
        backspaces,
        elapsed_us,
    )
}

fn run_path_or_command(
    session: &mut Session,
    expected: &str,
    raw_keys: &str,
) -> (String, bool, bool, usize, usize, usize, usize, u128) {
    session.reset(false);
    let start = Instant::now();
    let mut out = String::new();
    let mut total_keys = 0usize;
    let mut manual_switches = 0usize;
    let mut selections = 0usize;
    let mut backspaces = 0usize;
    let mut first_hit = true;

    for c in raw_keys.chars() {
        feed_char(session, c, &mut out, &mut total_keys);
    }
    if !session.frame.preedit.is_empty() {
        if session.frame.choices.first().map(String::as_str) == Some(expected) {
            feed_key(session, Key::Space, &mut out, &mut total_keys);
        } else if let Some(idx) = session.frame.choices.iter().position(|c| c == expected) {
            first_hit = false;
            selections += 1;
            feed_key(session, Key::Pick(idx), &mut out, &mut total_keys);
        } else {
            first_hit = false;
            feed_key(session, Key::Enter, &mut out, &mut total_keys);
        }
    }

    let direct_match = out == expected;
    if !direct_match {
        // Measure full user recovery cost: backspace corrupted text, Shift to English, retype, Shift back.
        let wrong_chars = out.chars().count();
        backspaces += wrong_chars;
        total_keys += wrong_chars;
        out.clear();

        manual_switches += 1;
        feed_key(session, Key::Shift, &mut out, &mut total_keys);
        for c in raw_keys.chars() {
            feed_char(session, c, &mut out, &mut total_keys);
        }
        manual_switches += 1;
        feed_key(session, Key::Shift, &mut out, &mut total_keys);
    }

    let elapsed_us = start.elapsed().as_micros();
    (
        out,
        direct_match,
        first_hit,
        total_keys,
        manual_switches,
        selections,
        backspaces,
        elapsed_us,
    )
}

fn parse_mode(s: &str) -> Result<AppLanguageMode> {
    match s.trim() {
        "follow_global" => Ok(AppLanguageMode::FollowGlobal),
        "remember_last" => Ok(AppLanguageMode::RememberLast),
        "force_chinese" => Ok(AppLanguageMode::ForceChinese),
        "force_english" => Ok(AppLanguageMode::ForceEnglish),
        other => anyhow::bail!("unknown mode: {other}"),
    }
}

fn parse_rules(spec: &str) -> Result<Vec<AppLanguageRule>> {
    let spec = spec.trim();
    if spec.is_empty() || spec == "-" {
        return Ok(Vec::new());
    }
    let mut rules = Vec::new();
    for item in spec.split(',') {
        let (app, mode) = item
            .split_once('=')
            .with_context(|| format!("invalid rule entry: {item}"))?;
        rules.push(AppLanguageRule {
            app: app.trim().to_string(),
            mode: parse_mode(mode)?,
        });
    }
    Ok(sanitize_app_rules(rules))
}

fn parse_modes_map(spec: &str) -> Result<HashMap<String, bool>> {
    let spec = spec.trim();
    let mut map = HashMap::new();
    if spec.is_empty() || spec == "-" {
        return Ok(map);
    }
    for item in spec.split(',') {
        let (app, lang) = item
            .split_once('=')
            .with_context(|| format!("invalid modes entry: {item}"))?;
        let en = match lang.trim() {
            "en" => true,
            "zh" => false,
            other => anyhow::bail!("invalid lang: {other}"),
        };
        map.insert(normalize_app_key(app), en);
    }
    Ok(map)
}

fn parse_lang(s: &str) -> Result<bool> {
    match s.trim() {
        "en" => Ok(true),
        "zh" => Ok(false),
        other => anyhow::bail!("invalid expected lang: {other}"),
    }
}

struct SimEntry {
    session: Session,
    app: String,
    pending_english: Option<bool>,
}

fn run_app_switch_task(engine: &mut Engine, line: &str) -> Result<CaseResult> {
    let cols: Vec<&str> = line.split('\t').collect();
    ensure!(cols.len() >= 8, "malformed app-switch row: {line}");
    let id = cols[0].to_string();
    let split = cols[1].to_string();
    let category = cols[2].to_string();
    let remember: bool = cols[3].parse()?;
    let rules = parse_rules(cols[4])?;
    let initial_modes = parse_modes_map(cols[5])?;
    let steps = cols[6];
    let note = cols[7].to_string();

    let start = Instant::now();
    let mut settings = Settings {
        remember,
        app_rules: rules,
        learning: false,
        ..Settings::default()
    };
    let mut tracker = AppModeTracker::new(initial_modes);
    let mut sessions: HashMap<u32, SimEntry> = HashMap::new();
    let mut passed = true;
    let mut detail = String::new();
    let mut manual_switches = 0usize;

    for raw_step in steps.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        if raw_step == "restart" {
            // Simulate full broker restart: serialize & reload settings + modes.json.
            let toml_text = settings.to_toml_string()?;
            let modes_json = tracker.to_modes_json()?;
            settings = Settings::from_toml_str(&toml_text)?;
            tracker = AppModeTracker::from_modes_json(&modes_json)?;
            sessions.clear();
            continue;
        }
        let (call_part, expect_part) = match raw_step.split_once('=') {
            Some((a, b)) if !a.starts_with("reload(") => (a.trim(), Some(b.trim())),
            _ => (raw_step, None),
        };
        let open = call_part
            .find('(')
            .with_context(|| format!("missing '(' in step {raw_step}"))?;
        let close = call_part
            .rfind(')')
            .with_context(|| format!("missing ')' in step {raw_step}"))?;
        let op = &call_part[..open];
        let args = &call_part[open + 1..close];

        match op {
            "focus" | "focus_control" => {
                let (app, pid_s) = args
                    .rsplit_once(',')
                    .with_context(|| format!("bad focus args: {args}"))?;
                let pid: u32 = pid_s.trim().parse()?;
                let within_app = op == "focus_control";
                if within_app {
                    tracker.on_blur(pid, true);
                }
                let en = tracker.on_focus(pid, app.trim(), within_app, &settings);
                let mut sess = engine.session(en)?;
                sess.reset(en);
                sessions.insert(
                    pid,
                    SimEntry {
                        session: sess,
                        app: app.trim().to_string(),
                        pending_english: None,
                    },
                );
                if let Some(exp_s) = expect_part {
                    let exp = parse_lang(exp_s)?;
                    if en != exp {
                        passed = false;
                        detail = format!("step {raw_step}: got {}, expected {exp_s}", if en { "en" } else { "zh" });
                        break;
                    }
                }
            }
            "blur" => {
                let pid: u32 = args.trim().parse()?;
                tracker.on_blur(pid, false);
                sessions.remove(&pid);
            }
            "shift" => {
                let pid: u32 = args.trim().parse()?;
                manual_switches += 1;
                let entry = sessions
                    .get_mut(&pid)
                    .with_context(|| format!("shift without active session pid={pid}"))?;
                let f = entry.session.input(Key::Shift);
                entry.pending_english = None;
                tracker.on_manual_shift(pid, &entry.app, f.english, &settings);
                if let Some(exp_s) = expect_part {
                    let exp = parse_lang(exp_s)?;
                    if f.english != exp {
                        passed = false;
                        detail = format!("step {raw_step}: got {}, expected {exp_s}", if f.english { "en" } else { "zh" });
                        break;
                    }
                }
            }
            "type" => {
                let (pid_s, text) = args
                    .split_once(',')
                    .with_context(|| format!("bad type args: {args}"))?;
                let pid: u32 = pid_s.trim().parse()?;
                let entry = sessions
                    .get_mut(&pid)
                    .with_context(|| format!("type without session pid={pid}"))?;
                for c in text.trim().chars() {
                    entry.session.input(Key::Char(c));
                }
            }
            "commit" | "esc" => {
                let pid: u32 = args.trim().parse()?;
                let entry = sessions
                    .get_mut(&pid)
                    .with_context(|| format!("{op} without session pid={pid}"))?;
                let key = if op == "commit" { Key::Space } else { Key::Esc };
                let mut f = entry.session.input(key);
                if f.preedit.is_empty()
                    && let Some(eng) = entry.pending_english.take()
                {
                    entry.session.set_english(eng);
                    f.english = eng;
                    tracker.sync_active_english(pid, &entry.app, eng);
                }
                if let Some(exp_s) = expect_part {
                    let exp = parse_lang(exp_s)?;
                    if f.english != exp {
                        passed = false;
                        detail = format!("step {raw_step}: got {}, expected {exp_s}", if f.english { "en" } else { "zh" });
                        break;
                    }
                }
            }
            "reload" => {
                let (rem_s, rules_s) = args
                    .split_once(',')
                    .with_context(|| format!("bad reload args: {args}"))?;
                settings.remember = rem_s.trim().parse()?;
                settings.app_rules = parse_rules(rules_s.trim())?;
                tracker.on_settings_reloaded(&settings);
                for (&pid, entry) in &mut sessions {
                    let desired = tracker.desired_english_after_reload(
                        &entry.app,
                        entry.session.is_english(),
                        &settings,
                    );
                    if entry.session.frame.preedit.is_empty() {
                        if let Some(eng) = desired {
                            entry.session.set_english(eng);
                            tracker.sync_active_english(pid, &entry.app, eng);
                        }
                        entry.pending_english = None;
                    } else {
                        // Must NOT change active composition language mid-composition.
                        entry.pending_english = desired;
                    }
                }
            }
            other => anyhow::bail!("unknown app-switch op: {other}"),
        }
    }

    Ok(CaseResult {
        suite: "app-switch".into(),
        id,
        split,
        category,
        expected: "pass".into(),
        actual: if passed { "pass".into() } else { detail },
        exact_match: passed,
        direct_match: passed,
        first_hit: passed,
        total_keys: manual_switches,
        manual_switches,
        selections: 0,
        backspaces: 0,
        elapsed_us: start.elapsed().as_micros(),
        note,
    })
}

fn run_regression_sentences(engine: &mut Engine, paths: &[&str]) -> Result<(usize, usize, usize, Vec<u128>, Vec<(String, String)>)> {
    let mut session = engine.session(false)?;
    let (mut total, mut first, mut visible) = (0usize, 0usize, 0usize);
    let mut key_times = Vec::new();
    let mut misses = Vec::new();
    for p in paths {
        let text = fs::read_to_string(p).with_context(|| format!("reading {p}"))?;
        for line in text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
            let mut parts = line.split('\t');
            let expected = parts.next().unwrap().trim();
            let raw = parts.next().context("missing pinyin column")?.trim();
            total += 1;
            session.reset(false);
            for c in raw.chars() {
                let t0 = Instant::now();
                session.input(Key::Char(c));
                key_times.push(t0.elapsed().as_micros());
            }
            let rank = session.frame.choices.iter().position(|w| w == expected);
            if rank == Some(0) {
                first += 1;
            } else {
                misses.push((
                    expected.to_string(),
                    session.frame.choices.first().cloned().unwrap_or_else(|| "-".into()),
                ));
            }
            if rank.is_some() {
                visible += 1;
            }
            session.input(Key::Esc);
        }
    }
    key_times.sort_unstable();
    Ok((total, first, visible, key_times, misses))
}

fn load_tsv_rows(path: &Path) -> Result<Vec<Vec<String>>> {
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let mut rows = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        rows.push(line.split('\t').map(|s| s.to_string()).collect());
    }
    Ok(rows)
}

fn main() -> Result<()> {
    let mut profile = Profile::Default;
    let mut literal_on = true;
    let mut packs_all = false;
    let mut continuous = false;
    let mut local = false;
    let mut edit = false;
    let mut out_dir: Option<PathBuf> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--continuous" => continuous = true,
            "--local" => {local=true;continuous=true;}
            "--edit" => {edit=true;continuous=true;}
            "--profile" => {
                profile = match args.next().as_deref() {
                    Some("default") => Profile::Default,
                    Some("offline") => Profile::Offline,
                    other => anyhow::bail!("invalid --profile {other:?}"),
                };
            }
            "--literal" => {
                literal_on = match args.next().as_deref() {
                    Some("on") => true,
                    Some("off") => false,
                    other => anyhow::bail!("invalid --literal {other:?}"),
                };
            }
            "--packs" => {
                packs_all = match args.next().as_deref() {
                    Some("all") => true,
                    Some("off") => false,
                    other => anyhow::bail!("invalid --packs {other:?}"),
                };
            }
            "--out-dir" => {
                out_dir = Some(PathBuf::from(args.next().context("missing --out-dir value")?));
            }
            other => anyhow::bail!("unknown arg: {other}"),
        }
    }

    let mut engine = Engine::open()?;
    engine.settings.learning = matches!(profile, Profile::Default);
    engine.settings.remember = matches!(profile, Profile::Default);
    engine.settings.chinese_punctuation = true;
    engine.settings.fuzzy = false;
    engine.settings.page = 5;
    engine.settings.emoji_picker = true;
    engine.settings.literal_protection = literal_on;
    engine.settings.domain_packs = if packs_all {
        DomainPacks::all()
    } else {
        DomainPacks::default()
    };
    engine.settings.mixed_learning = false;
    reload_mixed_learning(false);

    // 1. Regression on existing sentences.tsv + sentences-extra.tsv
    // Keep page=8 and learning=false for standard apples-to-apples sentence regression.
    let mut reg_engine = engine.reconfigured(
        Settings {
            learning: false,
            page: 8,
            literal_protection: literal_on,
            ..engine.settings.clone()
        },
        None,
    );
    let (reg_total, reg_first, reg_visible, reg_times, _reg_misses) =
        run_regression_sentences(&mut reg_engine, &["docs/sentences.tsv", "docs/sentences-extra.tsv"])?;
    let p50 = reg_times.get(reg_times.len() / 2).copied().unwrap_or(0);
    let p95 = reg_times.get(reg_times.len() * 95 / 100).copied().unwrap_or(0);
    let p99 = reg_times.get(reg_times.len() * 99 / 100).copied().unwrap_or(0);

    let mut results = Vec::new();
    let bench_dir = Path::new("docs/benchmarks/dev-input");

    // 2. Daily Chinese (100)
    {
        let mut session = engine.session(false)?;
        for cols in load_tsv_rows(&bench_dir.join("daily-zh.tsv"))? {
            ensure!(cols.len() >= 6, "bad daily-zh row");
            let (actual, first_hit, total_keys, manual_switches, selections, backspaces, elapsed_us) =
                run_zh_sentence(&mut session, &cols[3], &cols[4]);
            let exact = actual == cols[3];
            results.push(CaseResult {
                suite: "daily-zh".into(),
                id: cols[0].clone(),
                split: cols[1].clone(),
                category: cols[2].clone(),
                expected: cols[3].clone(),
                actual,
                exact_match: exact,
                direct_match: exact,
                first_hit,
                total_keys,
                manual_switches,
                selections,
                backspaces,
                elapsed_us,
                note: cols[5].clone(),
            });
        }
    }

    // 3. Dev Mixed (100)
    {
        let mut session = engine.session(false)?;
        for cols in load_tsv_rows(&bench_dir.join("dev-mixed.tsv"))? {
            ensure!(cols.len() >= 6, "bad dev-mixed row");
            let (actual, direct_match, first_hit, total_keys, manual_switches, selections, backspaces, elapsed_us) =
                if continuous { run_continuous(&mut session, &cols[3], &cols[4], local, edit) }
                else { run_mixed_sentence(&mut session, &cols[3], &cols[4]) };
            results.push(CaseResult {
                suite: "dev-mixed".into(),
                id: cols[0].clone(),
                split: cols[1].clone(),
                category: cols[2].clone(),
                expected: cols[3].clone(),
                actual: actual.clone(),
                exact_match: actual == cols[3],
                direct_match,
                first_hit,
                total_keys,
                manual_switches,
                selections,
                backspaces,
                elapsed_us,
                note: cols[5].clone(),
            });
        }
    }

    // 4. Paths & Commands (50)
    {
        let mut session = engine.session(false)?;
        for cols in load_tsv_rows(&bench_dir.join("paths-commands.tsv"))? {
            ensure!(cols.len() >= 6, "bad paths-commands row");
            let (actual, direct_match, first_hit, total_keys, manual_switches, selections, backspaces, elapsed_us) =
                run_path_or_command(&mut session, &cols[3], &cols[4]);
            results.push(CaseResult {
                suite: "paths-commands".into(),
                id: cols[0].clone(),
                split: cols[1].clone(),
                category: cols[2].clone(),
                expected: cols[3].clone(),
                actual: actual.clone(),
                exact_match: actual == cols[3],
                direct_match,
                first_hit,
                total_keys,
                manual_switches,
                selections,
                backspaces,
                elapsed_us,
                note: cols[5].clone(),
            });
        }
    }

    // 5. App Switch Tasks (50)
    {
        let raw = fs::read_to_string(bench_dir.join("app-switch.tsv"))?;
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            results.push(run_app_switch_task(&mut engine, line)?);
        }
    }

    // Summarize by suite & split
    println!(
        "PROFILE={} LITERAL={} REGRESSION total={} first={} visible={} p50_us={} p95_us={} p99_us={}",
        profile.as_str(),
        if literal_on { "on" } else { "off" },
        reg_total,
        reg_first,
        reg_visible,
        p50,
        p95,
        p99
    );

    let suites = ["daily-zh", "dev-mixed", "paths-commands", "app-switch"];
    let mut summary_lines = Vec::new();
    for suite in suites {
        for split in ["all", "dev", "holdout"] {
            let mut st = SplitStats::default();
            for r in results.iter().filter(|r| r.suite == suite && (split == "all" || r.split == split)) {
                st.add(r);
            }
            let line = format!(
                "SUITE={suite} SPLIT={split} total={} exact={} direct={} first={} keys={} switches={} selections={} backspaces={} elapsed_ms={:.2}",
                st.total,
                st.exact,
                st.direct,
                st.first_hits,
                st.total_keys,
                st.manual_switches,
                st.selections,
                st.backspaces,
                st.elapsed_us as f64 / 1000.0
            );
            println!("{line}");
            summary_lines.push(line);
        }
    }

    if let Some(dir) = out_dir {
        fs::create_dir_all(&dir)?;
        let mut details = String::from("suite\tid\tsplit\tcategory\texact_match\tdirect_match\tfirst_hit\ttotal_keys\tmanual_switches\tselections\tbackspaces\telapsed_us\texpected\tactual\tnote\n");
        let mut failures = String::from("suite\tid\tsplit\tcategory\texpected\tactual\tdirect_match\tmanual_switches\tbackspaces\tnote\n");
        for r in &results {
            details.push_str(&format!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                r.suite, r.id, r.split, r.category, r.exact_match, r.direct_match, r.first_hit,
                r.total_keys, r.manual_switches, r.selections, r.backspaces, r.elapsed_us,
                r.expected, r.actual, r.note
            ));
            if !r.exact_match || !r.direct_match {
                failures.push_str(&format!(
                    "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                    r.suite, r.id, r.split, r.category, r.expected, r.actual,
                    r.direct_match, r.manual_switches, r.backspaces, r.note
                ));
            }
        }
        fs::write(dir.join("details.tsv"), details)?;
        fs::write(dir.join("failures.tsv"), failures)?;
        fs::write(
            dir.join("summary.txt"),
            format!(
                "PROFILE={} LITERAL={} REGRESSION total={} first={} visible={} p50_us={} p95_us={} p99_us={}\n{}\n",
                profile.as_str(),
                if literal_on { "on" } else { "off" },
                reg_total, reg_first, reg_visible, p50, p95, p99,
                summary_lines.join("\n")
            ),
        )?;
    }

    Ok(())
}
