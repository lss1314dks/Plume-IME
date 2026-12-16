use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

use crate::Settings;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AppLanguageMode {
    FollowGlobal,
    #[default]
    RememberLast,
    ForceChinese,
    ForceEnglish,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppLanguageRule {
    pub app: String,
    pub mode: AppLanguageMode,
}

pub fn normalize_app_key(raw: &str) -> String {
    raw.trim().replace('/', "\\").to_ascii_lowercase()
}

pub fn app_basename(normalized: &str) -> &str {
    normalized.rsplit('\\').next().unwrap_or(normalized)
}

pub fn sanitize_app_rules(rules: Vec<AppLanguageRule>) -> Vec<AppLanguageRule> {
    let mut out = Vec::with_capacity(rules.len());
    let mut seen = HashSet::new();
    for rule in rules {
        let app = normalize_app_key(&rule.app);
        if app.is_empty() || !seen.insert(app.clone()) {
            continue;
        }
        out.push(AppLanguageRule { app, mode: rule.mode });
    }
    out
}

/// Match an application executable path or name against explicit rules.
/// Priority: full normalized path > exact executable filename > filename stem without `.exe`.
pub fn match_app_rule(rules: &[AppLanguageRule], app: &str) -> Option<AppLanguageMode> {
    let norm_app = normalize_app_key(app);
    if norm_app.is_empty() {
        return None;
    }
    let base = app_basename(&norm_app);
    let stem = base.strip_suffix(".exe");

    let mut by_basename = None;
    let mut by_stem = None;
    for rule in rules {
        let norm_rule = normalize_app_key(&rule.app);
        if norm_rule.is_empty() {
            continue;
        }
        if norm_rule == norm_app {
            return Some(rule.mode);
        }
        if !norm_rule.contains('\\') {
            if norm_rule == base && by_basename.is_none() {
                by_basename = Some(rule.mode);
            } else if !norm_rule.contains('.')
                && stem == Some(norm_rule.as_str())
                && by_stem.is_none()
            {
                by_stem = Some(rule.mode);
            }
        }
    }
    by_basename.or(by_stem)
}

pub fn effective_app_mode(settings: &Settings, app: &str) -> AppLanguageMode {
    if let Some(mode) = match_app_rule(&settings.app_rules, app) {
        return mode;
    }
    if settings.remember {
        AppLanguageMode::RememberLast
    } else {
        AppLanguageMode::FollowGlobal
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ActiveFocus {
    pid: u32,
    app: String,
    english: bool,
}

#[derive(Clone, Debug, Default)]
pub struct AppModeTracker {
    global_english: bool,
    saved: HashMap<String, bool>,
    active: Option<ActiveFocus>,
}

impl AppModeTracker {
    pub fn new(saved: HashMap<String, bool>) -> Self {
        let mut normalized = HashMap::with_capacity(saved.len());
        for (k, v) in saved {
            let norm = normalize_app_key(&k);
            if !norm.is_empty() {
                normalized.insert(norm, v);
            }
        }
        Self {
            global_english: false,
            saved: normalized,
            active: None,
        }
    }

    pub fn saved(&self) -> &HashMap<String, bool> {
        &self.saved
    }

    pub fn to_modes_json(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec(&self.saved)
    }

    pub fn from_modes_json(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        let map: HashMap<String, bool> = serde_json::from_slice(bytes)?;
        Ok(Self::new(map))
    }

    pub fn global_english(&self) -> bool {
        self.global_english
    }

    pub fn on_focus(&mut self, pid: u32, app: &str, within_app: bool, settings: &Settings) -> bool {
        let norm = normalize_app_key(app);
        if within_app
            && let Some(active) = &self.active
            && active.pid == pid
            && active.app == norm
        {
            return active.english;
        }

        let english = match effective_app_mode(settings, &norm) {
            AppLanguageMode::FollowGlobal => self.global_english,
            AppLanguageMode::RememberLast => self.saved.get(&norm).copied().unwrap_or(false),
            AppLanguageMode::ForceChinese => false,
            AppLanguageMode::ForceEnglish => true,
        };
        self.active = Some(ActiveFocus {
            pid,
            app: norm,
            english,
        });
        english
    }

    pub fn on_blur(&mut self, pid: u32, within_app: bool) {
        if !within_app && self.active.as_ref().is_some_and(|a| a.pid == pid) {
            self.active = None;
        }
    }

    /// Record a manual Shift toggle. Returns `true` when `modes.json` should be persisted.
    pub fn on_manual_shift(
        &mut self,
        pid: u32,
        app: &str,
        english: bool,
        settings: &Settings,
    ) -> bool {
        let norm = normalize_app_key(app);
        self.global_english = english;
        self.active = Some(ActiveFocus {
            pid,
            app: norm.clone(),
            english,
        });
        if effective_app_mode(settings, &norm) == AppLanguageMode::RememberLast {
            self.saved.insert(norm, english);
            return true;
        }
        false
    }

    /// Apply a deferred rule state to the active focus without polluting global state.
    pub fn sync_active_english(&mut self, pid: u32, app: &str, english: bool) {
        let norm = normalize_app_key(app);
        if let Some(active) = &mut self.active
            && active.pid == pid
            && active.app == norm
        {
            active.english = english;
        }
    }

    /// Clean up remembered entries that are no longer backed by `remember=true` or an explicit
    /// `RememberLast` rule. Returns `true` when `saved` changed.
    pub fn on_settings_reloaded(&mut self, settings: &Settings) -> bool {
        if settings.remember {
            return false;
        }
        let before = self.saved.len();
        self.saved
            .retain(|app, _| match_app_rule(&settings.app_rules, app) == Some(AppLanguageMode::RememberLast));
        self.saved.len() != before
    }

    /// When settings change while a session is open, only explicit forced modes override
    /// the session language (deferred until the active composition ends).
    pub fn desired_english_after_reload(
        &self,
        app: &str,
        current_english: bool,
        settings: &Settings,
    ) -> Option<bool> {
        let target = match match_app_rule(&settings.app_rules, app) {
            Some(AppLanguageMode::ForceChinese) => false,
            Some(AppLanguageMode::ForceEnglish) => true,
            _ => return None,
        };
        (target != current_english).then_some(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings_with(remember: bool, rules: &[(&str, AppLanguageMode)]) -> Settings {
        Settings {
            remember,
            app_rules: rules
                .iter()
                .map(|(app, mode)| AppLanguageRule {
                    app: (*app).to_string(),
                    mode: *mode,
                })
                .collect(),
            ..Settings::default()
        }
    }

    #[test]
    fn rule_matching_precedence_and_normalization() {
        let rules = sanitize_app_rules(vec![
            AppLanguageRule {
                app: "Code.EXE".into(),
                mode: AppLanguageMode::ForceEnglish,
            },
            AppLanguageRule {
                app: "D:/Work/Code.exe".into(),
                mode: AppLanguageMode::ForceChinese,
            },
            AppLanguageRule {
                app: "notepad".into(),
                mode: AppLanguageMode::FollowGlobal,
            },
            AppLanguageRule {
                app: "  code.exe ".into(),
                mode: AppLanguageMode::RememberLast,
            },
        ]);
        assert_eq!(rules.len(), 3);
        assert_eq!(
            match_app_rule(&rules, r"D:\Work\code.exe"),
            Some(AppLanguageMode::ForceChinese)
        );
        assert_eq!(
            match_app_rule(&rules, r"C:\Apps\Code.exe"),
            Some(AppLanguageMode::ForceEnglish)
        );
        assert_eq!(
            match_app_rule(&rules, r"C:\Windows\notepad.exe"),
            Some(AppLanguageMode::FollowGlobal)
        );
        assert_eq!(match_app_rule(&rules, r"C:\Apps\other.exe"), None);
    }

    #[test]
    fn manual_shift_survives_control_switch_and_resets_on_app_reentry() {
        let cfg = settings_with(true, &[("code.exe", AppLanguageMode::ForceEnglish)]);
        let mut tracker = AppModeTracker::default();
        assert!(tracker.on_focus(10, r"C:\Apps\code.exe", false, &cfg));
        assert!(!tracker.on_manual_shift(10, r"C:\Apps\code.exe", false, &cfg));
        tracker.on_blur(10, true);
        assert!(!tracker.on_focus(10, r"C:\Apps\code.exe", true, &cfg));
        tracker.on_blur(10, false);
        assert!(tracker.on_focus(10, r"C:\Apps\code.exe", false, &cfg));
    }

    #[test]
    fn force_entry_does_not_pollute_global_follow_apps() {
        let cfg = settings_with(
            true,
            &[
                ("code.exe", AppLanguageMode::ForceEnglish),
                ("notepad.exe", AppLanguageMode::FollowGlobal),
            ],
        );
        let mut tracker = AppModeTracker::default();
        assert!(!tracker.on_focus(1, r"C:\Windows\notepad.exe", false, &cfg));
        tracker.on_blur(1, false);
        assert!(tracker.on_focus(2, r"C:\Apps\code.exe", false, &cfg));
        tracker.on_blur(2, false);
        assert!(!tracker.on_focus(1, r"C:\Windows\notepad.exe", false, &cfg));
    }

    #[test]
    fn remember_off_preserves_explicit_remember_rules() {
        let mut cfg = settings_with(true, &[("chrome.exe", AppLanguageMode::RememberLast)]);
        let mut tracker = AppModeTracker::default();
        tracker.on_focus(1, r"C:\Apps\chrome.exe", false, &cfg);
        assert!(tracker.on_manual_shift(1, r"C:\Apps\chrome.exe", true, &cfg));
        tracker.on_focus(2, r"C:\Apps\notepad.exe", false, &cfg);
        assert!(tracker.on_manual_shift(2, r"C:\Apps\notepad.exe", true, &cfg));

        cfg.remember = false;
        assert!(tracker.on_settings_reloaded(&cfg));
        assert_eq!(tracker.saved().get(r"c:\apps\chrome.exe"), Some(&true));
        assert!(!tracker.saved().contains_key(r"c:\apps\notepad.exe"));
    }
}
