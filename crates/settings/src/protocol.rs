use serde::{Deserialize, Serialize};
use suyan_core::{MixedLearningEntry, PackInfo, Settings};

use crate::{
    books::Record,
    phrases::{PhraseItem, PhrasesPayload},
};

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum FrontendMsg {
    Ready,
    Window { cmd: WindowCmd },
    SaveSettings { settings: Settings },
    ResetSettings,
    ReloadEngine,
    ClearEmojiHistory,
    CheckUpdate,
    CopyLearningLocation,
    OpenLearningLocation,
    LoadPhrases,
    SavePhrases { items: Vec<PhraseItem> },
    OpenPhrasesExternal,
    LoadBooks,
    ImportBooks,
    DeleteBook { id: String },
    ExportBooks { learning: bool },
    LoadMixedLearning,
    DeleteMixedLearning { key: String, text: String },
    ClearMixedLearning,
    ExportMixedLearning,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WindowCmd {
    Drag,
    Minimize,
    ToggleMaximize,
    Close,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordDto {
    pub id: String,
    pub name: String,
    pub date: String,
    pub count: usize,
    pub skipped: usize,
    pub error: String,
}

impl From<&Record> for RecordDto {
    fn from(r: &Record) -> Self {
        Self {
            id: r.id.clone(),
            name: r.name.clone(),
            date: r.date.clone(),
            count: r.count,
            skipped: r.skipped,
            error: r.error.clone(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MixedLearningPayload {
    pub items: Vec<MixedLearningEntry>,
    pub path: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InitPayload {
    pub version: &'static str,
    pub settings: Settings,
    pub system_dark: bool,
    pub phrases_count: usize,
    pub mixed_learning_count: usize,
    pub pack_stats: Vec<PackInfo>,
    pub learning_location: String,
    pub learning_exists: bool,
    pub records: Vec<RecordDto>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatePayload {
    pub settings: Settings,
    pub system_dark: bool,
    pub phrases_count: usize,
    pub mixed_learning_count: usize,
    pub pack_stats: Vec<PackInfo>,
    pub learning_location: String,
    pub learning_exists: bool,
    pub records: Vec<RecordDto>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhrasesSavedPayload {
    pub ok: bool,
    pub error: String,
    pub conflict_rows: Vec<usize>,
    pub phrases_count: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowStatePayload {
    pub maximized: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DragStatePayload {
    pub active: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BusyPayload {
    pub busy: bool,
    pub message: String,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ToastKind {
    Info,
    Success,
    Warn,
    Error,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToastPayload {
    pub text: String,
    pub kind: ToastKind,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", content = "payload", rename_all = "camelCase")]
pub enum BackendEvent {
    Init(InitPayload),
    State(StatePayload),
    Phrases(PhrasesPayload),
    PhrasesSaved(PhrasesSavedPayload),
    MixedLearning(MixedLearningPayload),
    WindowState(WindowStatePayload),
    DragState(DragStatePayload),
    Busy(BusyPayload),
    Toast(ToastPayload),
}

/// Serializes a `BackendEvent` into a safe JS snippet that invokes `window.__SUYAN_RECEIVE__(event)`.
/// Escapes JS line terminators (U+2028/U+2029) and `</` sequences in addition to JSON escaping.
pub fn encode_receive_script(event: &BackendEvent) -> Result<String, serde_json::Error> {
    let json = serde_json::to_string(event)?;
    let safe = json
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
        .replace("</", "<\\/");
    Ok(format!(
        "window.__SUYAN_RECEIVE__ && window.__SUYAN_RECEIVE__({safe});"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frontend_msg_deserialization_matches_contract() {
        let cases = [
            r#"{"type":"ready"}"#,
            r#"{"type":"window","cmd":"drag"}"#,
            r#"{"type":"window","cmd":"minimize"}"#,
            r#"{"type":"window","cmd":"toggleMaximize"}"#,
            r#"{"type":"window","cmd":"close"}"#,
            r#"{"type":"saveSettings","settings":{"remember":true,"chinese_punctuation":true,"fuzzy":false,"learning":true,"page":5,"font":16,"theme":"Dark","fuzzy_retroflex":true,"fuzzy_nasals":true,"fuzzy_n_l":true,"emoji_picker":true,"emoji_history":true}}"#,
            r#"{"type":"saveSettings","settings":{"remember":true,"chinese_punctuation":true,"fuzzy":false,"learning":true,"page":5,"font":16,"theme":"Dark","fuzzy_retroflex":true,"fuzzy_nasals":true,"fuzzy_n_l":true,"emoji_picker":true,"emoji_history":true,"literal_protection":false,"app_rules":[{"app":"code.exe","mode":"force_english"},{"app":"wechat.exe","mode":"force_chinese"},{"app":"chrome.exe","mode":"remember_last"},{"app":"notepad.exe","mode":"follow_global"}]}}"#,
            r#"{"type":"resetSettings"}"#,
            r#"{"type":"reloadEngine"}"#,
            r#"{"type":"clearEmojiHistory"}"#,
            r#"{"type":"checkUpdate"}"#,
            r#"{"type":"copyLearningLocation"}"#,
            r#"{"type":"openLearningLocation"}"#,
            r#"{"type":"loadPhrases"}"#,
            r#"{"type":"savePhrases","items":[{"code":"dz","text":"地址"}]}"#,
            r#"{"type":"savePhrases","items":[{"code":"/bug","text":"问题：{{cursor}}\n日期：{{date}}"}]}"#,
            r#"{"type":"saveSettings","settings":{"remember":true,"chinese_punctuation":true,"fuzzy":false,"learning":true,"page":5,"font":16,"theme":"Dark","fuzzy_retroflex":true,"fuzzy_nasals":true,"fuzzy_n_l":true,"emoji_picker":true,"emoji_history":true,"literal_protection":true,"app_rules":[],"domain_packs":{"ai":true,"frontend":false,"backend":true,"database":false,"cli":true},"mixed_learning":false,"slash_templates":false}}"#,
            r#"{"type":"openPhrasesExternal"}"#,
            r#"{"type":"loadBooks"}"#,
            r#"{"type":"importBooks"}"#,
            r#"{"type":"deleteBook","id":"123.json"}"#,
            r#"{"type":"exportBooks","learning":true}"#,
            r#"{"type":"loadMixedLearning"}"#,
            r#"{"type":"deleteMixedLearning","key":"jiancharedis","text":"检查Redis"}"#,
            r#"{"type":"clearMixedLearning"}"#,
            r#"{"type":"exportMixedLearning"}"#,
            r#"{"type":"saveSettings","settings":{"remember":true,"chinese_punctuation":true,"fuzzy":false,"learning":true,"page":5,"font":16,"theme":"Dark","fuzzy_retroflex":true,"fuzzy_nasals":true,"fuzzy_n_l":true,"emoji_picker":true,"emoji_history":true,"literal_protection":true,"app_rules":[],"domain_packs":{"ai":true,"frontend":false,"backend":true,"database":false,"cli":true},"mixed_learning":false}}"#,
        ];
        for raw in cases {
            serde_json::from_str::<FrontendMsg>(raw)
                .unwrap_or_else(|e| panic!("failed to parse {raw}: {e}"));
        }
    }

    #[test]
    fn backend_event_escapes_script_injection_and_line_separators() {
        let ev = BackendEvent::Toast(ToastPayload {
            text: "a</script>\u{2028}\u{2029}\"\\'".into(),
            kind: ToastKind::Warn,
        });
        let script = encode_receive_script(&ev).unwrap();
        assert!(!script.contains("</script>"));
        assert!(!script.contains('\u{2028}'));
        assert!(!script.contains('\u{2029}'));
        assert!(script.contains("\"type\":\"toast\""));
        assert!(script.contains("\"kind\":\"warn\""));
    }
}
