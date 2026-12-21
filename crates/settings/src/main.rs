#![windows_subsystem = "windows"]

mod books;
mod phrases;
mod protocol;
mod win32;

use std::{
    borrow::Cow,
    fs,
    path::PathBuf,
    process::Command,
    thread,
    time::Duration,
};
use suyan_core::{
    Action as Control, PackInfo, Settings, Theme, all_pack_infos, beside, clear_mixed_learning_at,
    delete_mixed_learning_at, export_mixed_learning_tsv, home, ipc, load_mixed_learning_from,
    mixed_learning_path,
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::windows::WindowExtWindows,
    window::{Window, WindowBuilder},
};
use wry::{
    DragDropEvent, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows,
    http::{Response, StatusCode, header::CONTENT_TYPE},
};

use crate::{
    books::{Record, learning_location, read_records, resolve_record_path},
    protocol::{
        BackendEvent, BusyPayload, DragStatePayload, FrontendMsg, InitPayload,
        MixedLearningPayload, PhrasesSavedPayload, RecordDto, StatePayload, ToastKind,
        ToastPayload, WindowCmd, WindowStatePayload, encode_receive_script,
    },
};

const INDEX_HTML: &[u8] = include_bytes!("../ui/index.html");
const STYLES_CSS: &[u8] = include_bytes!("../ui/styles.css");
const APP_JS: &[u8] = include_bytes!("../ui/app.js");
const LOGO_SVG: &[u8] = include_bytes!("../../../resources/icons/suyan.svg");

fn build_init_script(initial_dark: bool) -> String {
    let theme = if initial_dark { "dark" } else { "light" };
    format!(
        r#"
(function () {{
  const initialTheme = '{theme}';
  const applyInitialTheme = function () {{
    if (document.documentElement) {{
      document.documentElement.dataset.theme = initialTheme;
    }}
  }};
  applyInitialTheme();
  document.addEventListener('DOMContentLoaded', applyInitialTheme, true);
  window.addEventListener('contextmenu', function (e) {{
    e.preventDefault();
  }}, true);
  window.addEventListener('keydown', function (e) {{
    const k = (e.key || '').toLowerCase();
    if (e.key === 'F5' || ((e.ctrlKey || e.metaKey) && (k === 'r' || k === 'p'))) {{
      e.preventDefault();
    }}
    if (e.altKey && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {{
      e.preventDefault();
    }}
  }}, true);
}})();
"#
    )
}

enum UserEvent {
    Ipc(String),
    ShowFallback,
    DragState(bool),
    DropFiles(Vec<PathBuf>),
    BusyMessage(String),
    ClearBusy,
    SettingsNotified {
        revision: u64,
        applied: bool,
    },
    ReloadDone {
        cfg: Settings,
        applied: bool,
        records: std::io::Result<Vec<Record>>,
        phrases_count: usize,
    },
    BooksLoaded {
        records: std::io::Result<Vec<Record>>,
        phrases_count: usize,
    },
    ImportDone {
        message: String,
        is_error: bool,
        applied: bool,
        records: std::io::Result<Vec<Record>>,
        phrases_count: usize,
    },
    DeleteDone {
        result: Result<bool, String>,
        records: std::io::Result<Vec<Record>>,
        phrases_count: usize,
    },
    ExportDone(Result<String, String>),
    PhrasesLoaded(phrases::PhrasesPayload),
    PhrasesSaved {
        result: Result<(usize, bool), phrases::ValidationError>,
    },
    MixedLearningLoaded(MixedLearningPayload),
    MixedLearningMutated {
        message: String,
        applied: bool,
        payload: MixedLearningPayload,
        is_error: bool,
    },
}

struct BusyGuard {
    proxy: EventLoopProxy<UserEvent>,
    armed: bool,
}

impl BusyGuard {
    fn new(proxy: EventLoopProxy<UserEvent>) -> Self {
        Self { proxy, armed: true }
    }

    fn disarm(mut self) {
        self.armed = false;
    }
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = self.proxy.send_event(UserEvent::ClearBusy);
        }
    }
}

struct AppState {
    cfg: Settings,
    system_dark: bool,
    records: Vec<Record>,
    phrases_count: usize,
    mixed_learning_count: usize,
    pack_stats: Vec<PackInfo>,
    busy: bool,
    revision: u64,
    shown: bool,
    drag_active: bool,
    last_maximized: bool,
    last_effective_dark: bool,
}

impl AppState {
    fn new(cfg: Settings, system_dark: bool) -> Self {
        let last_effective_dark = effective_dark(&cfg, system_dark);
        let records = read_records().unwrap_or_default();
        let phrases_count = phrases::count();
        let mixed_learning_count = load_mixed_learning_from(&mixed_learning_path()).len();
        let pack_stats = all_pack_infos();
        Self {
            cfg,
            system_dark,
            records,
            phrases_count,
            mixed_learning_count,
            pack_stats,
            busy: false,
            revision: 0,
            shown: false,
            drag_active: false,
            last_maximized: false,
            last_effective_dark,
        }
    }

    fn effective_dark(&self) -> bool {
        effective_dark(&self.cfg, self.system_dark)
    }

    fn record_dtos(&self) -> Vec<RecordDto> {
        self.records.iter().map(RecordDto::from).collect()
    }

    fn init_event(&self) -> BackendEvent {
        let loc = learning_location();
        BackendEvent::Init(InitPayload {
            version: env!("CARGO_PKG_VERSION"),
            settings: self.cfg.clone(),
            system_dark: self.system_dark,
            phrases_count: self.phrases_count,
            mixed_learning_count: self.mixed_learning_count,
            pack_stats: self.pack_stats.clone(),
            learning_exists: loc.is_dir(),
            learning_location: loc.display().to_string(),
            records: self.record_dtos(),
        })
    }

    fn state_event(&self) -> BackendEvent {
        let loc = learning_location();
        BackendEvent::State(StatePayload {
            settings: self.cfg.clone(),
            system_dark: self.system_dark,
            phrases_count: self.phrases_count,
            mixed_learning_count: self.mixed_learning_count,
            pack_stats: self.pack_stats.clone(),
            learning_exists: loc.is_dir(),
            learning_location: loc.display().to_string(),
            records: self.record_dtos(),
        })
    }

    fn sync_theme(&mut self, window: &Window, webview: &WebView) {
        let dark = self.effective_dark();
        if dark != self.last_effective_dark {
            self.last_effective_dark = dark;
            win32::apply_dwm_style(window.hwnd(), dark);
            let _ = webview.set_background_color(bg_rgba(dark));
        }
    }
}

fn effective_dark(cfg: &Settings, system_dark: bool) -> bool {
    match cfg.theme {
        Theme::Dark => true,
        Theme::Light => false,
        Theme::System => system_dark,
    }
}

fn bg_rgba(dark: bool) -> (u8, u8, u8, u8) {
    if dark {
        (0x16, 0x18, 0x1d, 255)
    } else {
        (0xf7, 0xf7, 0xf9, 255)
    }
}

fn send_event(webview: &WebView, event: &BackendEvent) {
    if let Ok(script) = encode_receive_script(event) {
        let _ = webview.evaluate_script(&script);
    }
}

fn send_toast(webview: &WebView, text: impl Into<String>, kind: ToastKind) {
    send_event(
        webview,
        &BackendEvent::Toast(ToastPayload {
            text: text.into(),
            kind,
        }),
    );
}

fn send_busy(webview: &WebView, busy: bool, message: impl Into<String>) {
    send_event(
        webview,
        &BackendEvent::Busy(BusyPayload {
            busy,
            message: message.into(),
        }),
    );
}

fn spawn_notify_settings(proxy: EventLoopProxy<UserEvent>, revision: u64) {
    thread::spawn(move || {
        let applied = ipc::control(Control::ReloadSettings);
        let _ = proxy.send_event(UserEvent::SettingsNotified { revision, applied });
    });
}

fn run_import_job(paths: Vec<PathBuf>, proxy: &EventLoopProxy<UserEvent>) {
    let (message, is_error) = match books::import(paths) {
        Ok(msg) => (msg, false),
        Err(e) => (e.to_string(), true),
    };
    let applied = ipc::control(Control::Reload);
    let records = read_records();
    let phrases_count = phrases::count();
    let _ = proxy.send_event(UserEvent::ImportDone {
        message,
        is_error,
        applied,
        records,
        phrases_count,
    });
}

fn handle_custom_protocol(path: &str) -> Response<Cow<'static, [u8]>> {
    let (status, mime, body): (StatusCode, &str, &'static [u8]) = match path {
        "" | "/" | "/index.html" => (StatusCode::OK, "text/html; charset=utf-8", INDEX_HTML),
        "/styles.css" => (StatusCode::OK, "text/css; charset=utf-8", STYLES_CSS),
        "/app.js" => (
            StatusCode::OK,
            "application/javascript; charset=utf-8",
            APP_JS,
        ),
        "/logo.svg" => (StatusCode::OK, "image/svg+xml", LOGO_SVG),
        _ => (StatusCode::NOT_FOUND, "text/plain; charset=utf-8", b"Not Found"),
    };
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, mime)
        .body(Cow::Borrowed(body))
        .unwrap()
}

fn shutdown(
    webview: &mut Option<WebView>,
    web_context: &mut Option<WebContext>,
    window: &mut Option<Window>,
    control_flow: &mut ControlFlow,
) {
    if let Some(w) = window.as_ref() {
        w.set_visible(false);
    }
    drop(webview.take());
    drop(web_context.take());
    drop(window.take());
    *control_flow = ControlFlow::Exit;
}

fn handle_ipc_message(
    raw: &str,
    state: &mut AppState,
    window: &Window,
    webview: &WebView,
    proxy: &EventLoopProxy<UserEvent>,
) -> bool {
    let Ok(msg) = serde_json::from_str::<FrontendMsg>(raw) else {
        return false;
    };

    match msg {
        FrontendMsg::Ready => {
            state.last_maximized = win32::is_window_maximized(window.hwnd());
            win32::set_window_corners(window.hwnd(), !state.last_maximized);
            send_event(webview, &state.init_event());
            send_event(
                webview,
                &BackendEvent::WindowState(WindowStatePayload {
                    maximized: state.last_maximized,
                }),
            );
            if !state.shown {
                state.shown = true;
                window.set_visible(true);
                window.set_focus();
            }
        }
        FrontendMsg::Window { cmd } => match cmd {
            WindowCmd::Drag => {
                let _ = window.drag_window();
            }
            WindowCmd::Minimize => {
                window.set_minimized(true);
            }
            WindowCmd::ToggleMaximize => {
                let next = !win32::is_window_maximized(window.hwnd());
                window.set_maximized(next);
                win32::set_window_corners(window.hwnd(), !next);
                state.last_maximized = next;
                send_event(
                    webview,
                    &BackendEvent::WindowState(WindowStatePayload { maximized: next }),
                );
            }
            WindowCmd::Close => return true,
        },
        FrontendMsg::SaveSettings { mut settings } => {
            if state.busy {
                send_event(webview, &state.state_event());
                send_toast(webview, "当前有操作正在进行，请稍候", ToastKind::Warn);
                return false;
            }
            settings.page = settings.page.clamp(5, 9);
            settings.font = settings.font.clamp(14, 22);
            settings.app_rules = suyan_core::sanitize_app_rules(settings.app_rules);
            state.revision = state.revision.wrapping_add(1);
            let rev = state.revision;
            if let Err(e) = settings.save() {
                send_event(webview, &state.state_event());
                send_toast(webview, format!("保存失败：{e}"), ToastKind::Error);
            } else {
                state.cfg = settings;
                state.sync_theme(window, webview);
                send_event(webview, &state.state_event());
                spawn_notify_settings(proxy.clone(), rev);
            }
        }
        FrontendMsg::ResetSettings => {
            if state.busy {
                return false;
            }
            state.revision = state.revision.wrapping_add(1);
            let rev = state.revision;
            let defaults = Settings::default();
            if let Err(e) = defaults.save() {
                send_toast(webview, format!("保存失败：{e}"), ToastKind::Error);
            } else {
                state.cfg = defaults;
                state.sync_theme(window, webview);
                send_event(webview, &state.state_event());
                send_toast(webview, "已恢复默认设置", ToastKind::Success);
                spawn_notify_settings(proxy.clone(), rev);
            }
        }
        FrontendMsg::ReloadEngine => {
            if state.busy {
                return false;
            }
            state.busy = true;
            state.revision = state.revision.wrapping_add(1);
            send_busy(webview, true, "正在重新加载…");
            let proxy = proxy.clone();
            thread::spawn(move || {
                let guard = BusyGuard::new(proxy.clone());
                let cfg = Settings::load();
                let applied = ipc::control(Control::Reload);
                let records = read_records();
                let phrases_count = phrases::count();
                let _ = proxy.send_event(UserEvent::ReloadDone {
                    cfg,
                    applied,
                    records,
                    phrases_count,
                });
                guard.disarm();
            });
        }
        FrontendMsg::ClearEmojiHistory => {
            if state.busy {
                return false;
            }
            state.revision = state.revision.wrapping_add(1);
            let rev = state.revision;
            match suyan_core::request_emoji_clear(&home().join("emoji_mru.json")) {
                Ok(()) => {
                    send_toast(
                        webview,
                        "已清空 Emoji 记录，重新打开面板后生效",
                        ToastKind::Success,
                    );
                    spawn_notify_settings(proxy.clone(), rev);
                }
                Err(e) => {
                    send_toast(
                        webview,
                        format!("清空 Emoji 记录失败：{e}"),
                        ToastKind::Error,
                    );
                }
            }
        }
        FrontendMsg::CheckUpdate => {
            let script = beside("update.ps1");
            let shell = std::env::var_os("SystemRoot")
                .filter(|v| !v.is_empty())
                .map(|root| PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
                .unwrap_or_else(|| PathBuf::from("powershell.exe"));
            let pid = std::process::id().to_string();
            let launched = script.is_file()
                && win32::spawn_detached(
                    || {
                        let mut cmd = Command::new(&shell);
                        cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
                            .arg(&script)
                            .arg(env!("CARGO_PKG_VERSION"))
                            .arg(&pid);
                        cmd
                    },
                    true,
                )
                .is_ok();
            if !launched {
                send_toast(
                    webview,
                    "无法启动更新程序，请从 GitHub Releases 下载新版。",
                    ToastKind::Error,
                );
            }
        }
        FrontendMsg::CopyLearningLocation => {
            let path_text = learning_location().display().to_string();
            match win32::copy_text_to_clipboard(&path_text) {
                Ok(()) => send_toast(webview, "路径已复制", ToastKind::Success),
                Err(e) => send_toast(webview, e.to_string(), ToastKind::Error),
            }
        }
        FrontendMsg::OpenLearningLocation => {
            let path = learning_location();
            if let Some(dir) = path.ancestors().take(3).find(|p| p.is_dir()) {
                let dir = dir.to_path_buf();
                if win32::spawn_detached(
                    || {
                        let mut cmd = Command::new("explorer.exe");
                        cmd.arg(&dir);
                        cmd
                    },
                    false,
                )
                .is_err()
                {
                    send_toast(webview, "无法打开文件夹", ToastKind::Error);
                }
            } else {
                send_toast(webview, "尚未生成本地词库", ToastKind::Warn);
            }
        }
        FrontendMsg::LoadPhrases => {
            let proxy = proxy.clone();
            thread::spawn(move || {
                let payload = phrases::load();
                let _ = proxy.send_event(UserEvent::PhrasesLoaded(payload));
            });
        }
        FrontendMsg::SavePhrases { items } => {
            if state.busy {
                send_event(
                    webview,
                    &BackendEvent::PhrasesSaved(PhrasesSavedPayload {
                        ok: false,
                        error: "当前有操作正在进行，请稍候".into(),
                        conflict_rows: vec![],
                        phrases_count: state.phrases_count,
                    }),
                );
                return false;
            }
            if let Err(err) = phrases::validate_items(&items) {
                send_event(
                    webview,
                    &BackendEvent::PhrasesSaved(PhrasesSavedPayload {
                        ok: false,
                        error: err.message,
                        conflict_rows: err.conflict_rows,
                        phrases_count: state.phrases_count,
                    }),
                );
                return false;
            }
            state.busy = true;
            state.revision = state.revision.wrapping_add(1);
            send_busy(webview, true, "正在保存短语…");
            let proxy = proxy.clone();
            thread::spawn(move || {
                let guard = BusyGuard::new(proxy.clone());
                let result = phrases::save(&items).map(|count| {
                    let applied = ipc::control(Control::Reload);
                    (count, applied)
                });
                let _ = proxy.send_event(UserEvent::PhrasesSaved { result });
                guard.disarm();
            });
        }
        FrontendMsg::OpenPhrasesExternal => {
            match phrases::ensure_file_exists().and_then(|p| {
                win32::open_file_external(&p).map_err(std::io::Error::other)
            }) {
                Ok(()) => {}
                Err(e) => send_toast(webview, format!("无法打开短语文件：{e}"), ToastKind::Error),
            }
        }
        FrontendMsg::LoadBooks => {
            if state.busy {
                return false;
            }
            let proxy = proxy.clone();
            thread::spawn(move || {
                let records = read_records();
                let phrases_count = phrases::count();
                let _ = proxy.send_event(UserEvent::BooksLoaded {
                    records,
                    phrases_count,
                });
            });
        }
        FrontendMsg::ImportBooks => {
            if state.busy {
                return false;
            }
            state.busy = true;
            state.revision = state.revision.wrapping_add(1);
            send_busy(webview, true, "等待选择文件…");
            let dialog = rfd::FileDialog::new()
                .set_title("导入词库")
                .add_filter("词库文件 (*.txt, *.tsv)", &["txt", "tsv"])
                .set_parent(window);
            let proxy = proxy.clone();
            thread::spawn(move || {
                let guard = BusyGuard::new(proxy.clone());
                let Some(paths) = dialog.pick_files() else {
                    return;
                };
                if paths.is_empty() {
                    return;
                }
                let _ = proxy.send_event(UserEvent::BusyMessage("正在导入…".into()));
                run_import_job(paths, &proxy);
                guard.disarm();
            });
        }
        FrontendMsg::DeleteBook { id } => {
            if state.busy {
                return false;
            }
            let Some(path) = resolve_record_path(&state.records, &id) else {
                send_toast(webview, "未找到要删除的词库记录", ToastKind::Error);
                return false;
            };
            state.busy = true;
            state.revision = state.revision.wrapping_add(1);
            send_busy(webview, true, "正在删除…");
            let proxy = proxy.clone();
            thread::spawn(move || {
                let guard = BusyGuard::new(proxy.clone());
                let result = match fs::remove_file(&path) {
                    Ok(()) => Ok(ipc::control(Control::Reload)),
                    Err(e) => Err(format!("删除词库失败：{e}")),
                };
                let records = read_records();
                let phrases_count = phrases::count();
                let _ = proxy.send_event(UserEvent::DeleteDone {
                    result,
                    records,
                    phrases_count,
                });
                guard.disarm();
            });
        }
        FrontendMsg::ExportBooks { learning } => {
            if state.busy {
                return false;
            }
            state.busy = true;
            state.revision = state.revision.wrapping_add(1);
            send_busy(webview, true, "等待导出…");
            let mut dialog = rfd::FileDialog::new()
                .set_title(if learning { "导出学习记录" } else { "导出合并词库" })
                .set_file_name(if learning {
                    "轻羽学习词库.tsv"
                } else {
                    "轻羽导入词库.tsv"
                })
                .add_filter("TSV 词库 (*.tsv)", &["tsv"])
                .set_parent(window);
            let home_dir = home();
            if home_dir.is_dir() {
                dialog = dialog.set_directory(home_dir);
            }
            let proxy = proxy.clone();
            thread::spawn(move || {
                let guard = BusyGuard::new(proxy.clone());
                let Some(path) = dialog.save_file() else {
                    return;
                };
                let _ = proxy.send_event(UserEvent::BusyMessage("正在导出…".into()));
                let res = if learning {
                    books::export_learning(path)
                } else {
                    books::export(path)
                };
                let _ = proxy.send_event(UserEvent::ExportDone(res.map_err(|e| e.to_string())));
                guard.disarm();
            });
        }
        FrontendMsg::LoadMixedLearning => {
            let proxy = proxy.clone();
            thread::spawn(move || {
                let path = mixed_learning_path();
                let items = load_mixed_learning_from(&path);
                let _ = proxy.send_event(UserEvent::MixedLearningLoaded(MixedLearningPayload {
                    items,
                    path: path.display().to_string(),
                }));
            });
        }
        FrontendMsg::DeleteMixedLearning { key, text } => {
            if state.busy {
                return false;
            }
            state.busy = true;
            state.revision = state.revision.wrapping_add(1);
            send_busy(webview, true, "正在删除记录…");
            let proxy = proxy.clone();
            thread::spawn(move || {
                let guard = BusyGuard::new(proxy.clone());
                let path = mixed_learning_path();
                let (message, is_error, applied) = match delete_mixed_learning_at(&path, &key, &text)
                {
                    Ok(true) => ("已删除该条混输学习记录".to_owned(), false, ipc::control(Control::ReloadSettings)),
                    Ok(false) => ("记录已不存在".to_owned(), false, true),
                    Err(e) => (format!("删除混输记录失败：{e}"), true, true),
                };
                let items = load_mixed_learning_from(&path);
                let _ = proxy.send_event(UserEvent::MixedLearningMutated {
                    message,
                    applied,
                    payload: MixedLearningPayload {
                        items,
                        path: path.display().to_string(),
                    },
                    is_error,
                });
                guard.disarm();
            });
        }
        FrontendMsg::ClearMixedLearning => {
            if state.busy {
                return false;
            }
            state.busy = true;
            state.revision = state.revision.wrapping_add(1);
            send_busy(webview, true, "正在清空记录…");
            let proxy = proxy.clone();
            thread::spawn(move || {
                let guard = BusyGuard::new(proxy.clone());
                let path = mixed_learning_path();
                let (message, is_error, applied) = match clear_mixed_learning_at(&path) {
                    Ok(()) => ("已清空混输学习记录".to_owned(), false, ipc::control(Control::ReloadSettings)),
                    Err(e) => (format!("清空混输记录失败：{e}"), true, true),
                };
                let items = load_mixed_learning_from(&path);
                let _ = proxy.send_event(UserEvent::MixedLearningMutated {
                    message,
                    applied,
                    payload: MixedLearningPayload {
                        items,
                        path: path.display().to_string(),
                    },
                    is_error,
                });
                guard.disarm();
            });
        }
        FrontendMsg::ExportMixedLearning => {
            if state.busy {
                return false;
            }
            state.busy = true;
            state.revision = state.revision.wrapping_add(1);
            send_busy(webview, true, "等待导出…");
            let mut dialog = rfd::FileDialog::new()
                .set_title("导出混输学习记录")
                .set_file_name("轻羽混输学习记录.tsv")
                .add_filter("TSV 文件 (*.tsv)", &["tsv"])
                .set_parent(window);
            let home_dir = home();
            if home_dir.is_dir() {
                dialog = dialog.set_directory(home_dir);
            }
            let proxy = proxy.clone();
            thread::spawn(move || {
                let guard = BusyGuard::new(proxy.clone());
                let Some(path) = dialog.save_file() else {
                    return;
                };
                let _ = proxy.send_event(UserEvent::BusyMessage("正在导出…".into()));
                let items = load_mixed_learning_from(&mixed_learning_path());
                let res = export_mixed_learning_tsv(&path, &items)
                    .map(|n| format!("已导出 {n} 条混输学习记录"))
                    .map_err(|e| format!("导出混输记录失败：{e}"));
                let _ = proxy.send_event(UserEvent::ExportDone(res));
                guard.disarm();
            });
        }
    }

    false
}

fn main() {
    // Keep the job handle open until process exit so Windows terminates all
    // WebView2 child processes immediately when suyan-settings closes.
    let _job_handle = win32::attach_kill_on_close_job();

    let cfg = Settings::load();
    let system_dark = win32::is_system_dark();
    let initial_dark = effective_dark(&cfg, system_dark);

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = match WindowBuilder::new()
        .with_title("轻羽输入法设置")
        .with_decorations(false)
        .with_resizable(true)
        .with_visible(false)
        .with_inner_size(LogicalSize::new(920.0, 660.0))
        .with_min_inner_size(LogicalSize::new(760.0, 560.0))
        .build(&event_loop)
    {
        Ok(w) => w,
        Err(e) => {
            win32::show_error_dialog("无法启动轻羽输入法设置", &format!("创建设置窗口失败：{e}"));
            std::process::exit(1);
        }
    };

    win32::set_window_icon(window.hwnd());
    window.set_undecorated_shadow(true);
    win32::apply_dwm_style(window.hwnd(), initial_dark);
    let outer = window.outer_size();
    win32::center_window_on_work_area(window.hwnd(), outer.width as i32, outer.height as i32);

    let webview_dir = home().join("webview2");
    let _ = fs::create_dir_all(&webview_dir);
    let mut web_context = WebContext::new(Some(webview_dir));

    let ipc_proxy = proxy.clone();
    let drop_proxy = proxy.clone();
    let webview = match WebViewBuilder::new_with_web_context(&mut web_context)
        .with_custom_protocol("suyan".into(), move |_id, request| {
            handle_custom_protocol(request.uri().path())
        })
        .with_url("http://suyan.localhost/index.html")
        .with_background_color(bg_rgba(initial_dark))
        .with_devtools(cfg!(debug_assertions))
        .with_browser_accelerator_keys(cfg!(debug_assertions))
        .with_initialization_script(build_init_script(initial_dark))
        .with_ipc_handler(move |request| {
            let _ = ipc_proxy.send_event(UserEvent::Ipc(request.into_body()));
        })
        .with_drag_drop_handler(move |event| match event {
            DragDropEvent::Enter { .. } | DragDropEvent::Over { .. } => {
                let _ = drop_proxy.send_event(UserEvent::DragState(true));
                true
            }
            DragDropEvent::Leave => {
                let _ = drop_proxy.send_event(UserEvent::DragState(false));
                true
            }
            DragDropEvent::Drop { paths, .. } => {
                let _ = drop_proxy.send_event(UserEvent::DragState(false));
                if !paths.is_empty() {
                    let _ = drop_proxy.send_event(UserEvent::DropFiles(paths));
                }
                true
            }
            _ => false,
        })
        .build(&window)
    {
        Ok(wv) => wv,
        Err(e) => {
            win32::show_error_dialog(
                "无法启动轻羽输入法设置",
                &format!(
                    "未能初始化 WebView2 运行时组件，无法打开设置窗口。\n\n请安装或修复 Microsoft Edge WebView2 Runtime 后重试。\n\n详细信息：{e}"
                ),
            );
            std::process::exit(1);
        }
    };

    let mut state = AppState::new(cfg, system_dark);
    let mut window = Some(window);
    let mut webview = Some(webview);
    let mut web_context = Some(web_context);

    // Fallback guard: never leave the window permanently hidden if frontend `ready` fails to fire.
    let fallback_proxy = proxy.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(4));
        let _ = fallback_proxy.send_event(UserEvent::ShowFallback);
    });

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        // Keep job handle alive until process termination.
        let _keep_job = &_job_handle;

        match event {
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested => {
                    shutdown(&mut webview, &mut web_context, &mut window, control_flow);
                }
                WindowEvent::Resized(_) => {
                    if let (Some(w), Some(wv)) = (window.as_ref(), webview.as_ref()) {
                        let max = win32::is_window_maximized(w.hwnd());
                        if max != state.last_maximized {
                            state.last_maximized = max;
                            win32::set_window_corners(w.hwnd(), !max);
                            send_event(
                                wv,
                                &BackendEvent::WindowState(WindowStatePayload { maximized: max }),
                            );
                        }
                    }
                }
                WindowEvent::ThemeChanged(theme) => {
                    if let (Some(w), Some(wv)) = (window.as_ref(), webview.as_ref()) {
                        state.system_dark = matches!(theme, tao::window::Theme::Dark);
                        state.sync_theme(w, wv);
                        send_event(wv, &state.state_event());
                    }
                }
                _ => {}
            },
            Event::UserEvent(user_event) => {
                let (Some(w), Some(wv)) = (window.as_ref(), webview.as_ref()) else {
                    return;
                };
                match user_event {
                    UserEvent::Ipc(raw) => {
                        if handle_ipc_message(&raw, &mut state, w, wv, &proxy) {
                            shutdown(&mut webview, &mut web_context, &mut window, control_flow);
                        }
                    }
                    UserEvent::ShowFallback => {
                        if !state.shown {
                            state.shown = true;
                            state.last_maximized = win32::is_window_maximized(w.hwnd());
                            win32::set_window_corners(w.hwnd(), !state.last_maximized);
                            send_event(wv, &state.init_event());
                            send_event(
                                wv,
                                &BackendEvent::WindowState(WindowStatePayload {
                                    maximized: state.last_maximized,
                                }),
                            );
                            w.set_visible(true);
                            w.set_focus();
                        }
                    }
                    UserEvent::DragState(active) => {
                        if state.drag_active != active {
                            state.drag_active = active;
                            send_event(
                                wv,
                                &BackendEvent::DragState(DragStatePayload { active }),
                            );
                        }
                    }
                    UserEvent::DropFiles(paths) => {
                        if paths.is_empty() {
                            return;
                        }
                        if state.busy {
                            send_toast(wv, "当前有操作正在进行，请稍候", ToastKind::Warn);
                            return;
                        }
                        state.busy = true;
                        state.revision = state.revision.wrapping_add(1);
                        send_busy(wv, true, "正在导入…");
                        let proxy = proxy.clone();
                        thread::spawn(move || {
                            let guard = BusyGuard::new(proxy.clone());
                            run_import_job(paths, &proxy);
                            guard.disarm();
                        });
                    }
                    UserEvent::BusyMessage(msg) => {
                        if state.busy {
                            send_busy(wv, true, msg);
                        }
                    }
                    UserEvent::ClearBusy => {
                        if state.busy {
                            state.busy = false;
                            send_busy(wv, false, "");
                        }
                    }
                    UserEvent::SettingsNotified { revision, applied } => {
                        if !applied && state.revision == revision {
                            send_toast(
                                wv,
                                "已保存，未确认生效，请重新加载或重启输入法",
                                ToastKind::Warn,
                            );
                        }
                    }
                    UserEvent::ReloadDone {
                        cfg,
                        applied,
                        records,
                        phrases_count,
                    } => {
                        state.busy = false;
                        state.cfg = cfg;
                        state.phrases_count = phrases_count;
                        state.mixed_learning_count = load_mixed_learning_from(&mixed_learning_path()).len();
                        state.sync_theme(w, wv);
                        send_busy(wv, false, "");
                        let err_msg = match records {
                            Ok(r) => {
                                state.records = r;
                                None
                            }
                            Err(e) => Some(format!("读取词库失败：{e}")),
                        };
                        send_event(wv, &state.state_event());
                        if let Some(err) = err_msg {
                            send_toast(wv, err, ToastKind::Error);
                        } else if !applied {
                            send_toast(
                                wv,
                                "未确认生效，请重新加载或重启输入法",
                                ToastKind::Warn,
                            );
                        } else {
                            send_toast(wv, "已重新加载", ToastKind::Success);
                        }
                    }
                    UserEvent::BooksLoaded {
                        records,
                        phrases_count,
                    } => {
                        state.phrases_count = phrases_count;
                        match records {
                            Ok(r) => {
                                state.records = r;
                                send_event(wv, &state.state_event());
                            }
                            Err(e) => {
                                send_event(wv, &state.state_event());
                                send_toast(wv, format!("读取词库失败：{e}"), ToastKind::Error);
                            }
                        }
                    }
                    UserEvent::ImportDone {
                        message,
                        is_error,
                        applied,
                        records,
                        phrases_count,
                    } => {
                        state.busy = false;
                        state.phrases_count = phrases_count;
                        send_busy(wv, false, "");
                        let read_err = match records {
                            Ok(r) => {
                                state.records = r;
                                None
                            }
                            Err(e) => Some(format!("读取词库失败：{e}")),
                        };
                        send_event(wv, &state.state_event());
                        if let Some(err) = read_err {
                            send_toast(wv, err, ToastKind::Error);
                        } else if is_error {
                            send_toast(wv, message, ToastKind::Error);
                        } else if !applied {
                            send_toast(
                                wv,
                                format!("{message}，未确认生效，请重新加载或重启输入法"),
                                ToastKind::Warn,
                            );
                        } else {
                            send_toast(wv, message, ToastKind::Success);
                        }
                    }
                    UserEvent::DeleteDone {
                        result,
                        records,
                        phrases_count,
                    } => {
                        state.busy = false;
                        state.phrases_count = phrases_count;
                        send_busy(wv, false, "");
                        let read_err = match records {
                            Ok(r) => {
                                state.records = r;
                                None
                            }
                            Err(e) => Some(format!("读取词库失败：{e}")),
                        };
                        send_event(wv, &state.state_event());
                        if let Some(err) = read_err {
                            send_toast(wv, err, ToastKind::Error);
                        } else {
                            match result {
                                Ok(true) => send_toast(wv, "已删除词库记录", ToastKind::Success),
                                Ok(false) => send_toast(
                                    wv,
                                    "已删除，未确认生效，请重新加载或重启输入法",
                                    ToastKind::Warn,
                                ),
                                Err(e) => send_toast(wv, e, ToastKind::Error),
                            }
                        }
                    }
                    UserEvent::ExportDone(result) => {
                        state.busy = false;
                        send_busy(wv, false, "");
                        match result {
                            Ok(msg) => send_toast(wv, msg, ToastKind::Success),
                            Err(e) => send_toast(wv, e, ToastKind::Error),
                        }
                    }
                    UserEvent::PhrasesLoaded(payload) => {
                        send_event(wv, &BackendEvent::Phrases(payload));
                    }
                    UserEvent::MixedLearningLoaded(payload) => {
                        state.mixed_learning_count = payload.items.len();
                        send_event(wv, &state.state_event());
                        send_event(wv, &BackendEvent::MixedLearning(payload));
                    }
                    UserEvent::MixedLearningMutated {
                        message,
                        applied,
                        payload,
                        is_error,
                    } => {
                        state.busy = false;
                        state.mixed_learning_count = payload.items.len();
                        send_busy(wv, false, "");
                        send_event(wv, &state.state_event());
                        send_event(wv, &BackendEvent::MixedLearning(payload));
                        if is_error {
                            send_toast(wv, message, ToastKind::Error);
                        } else if !applied {
                            send_toast(
                                wv,
                                format!("{message}，未确认生效，请重新加载或重启输入法"),
                                ToastKind::Warn,
                            );
                        } else {
                            send_toast(wv, message, ToastKind::Success);
                        }
                    }
                    UserEvent::PhrasesSaved { result } => {
                        state.busy = false;
                        send_busy(wv, false, "");
                        match result {
                            Ok((count, applied)) => {
                                state.phrases_count = count;
                                send_event(
                                    wv,
                                    &BackendEvent::PhrasesSaved(PhrasesSavedPayload {
                                        ok: true,
                                        error: String::new(),
                                        conflict_rows: vec![],
                                        phrases_count: count,
                                    }),
                                );
                                send_event(wv, &state.state_event());
                                if applied {
                                    send_toast(wv, "已保存自定义短语", ToastKind::Success);
                                } else {
                                    send_toast(
                                        wv,
                                        "已保存，未确认生效，请重新加载或重启输入法",
                                        ToastKind::Warn,
                                    );
                                }
                            }
                            Err(err) => {
                                send_event(
                                    wv,
                                    &BackendEvent::PhrasesSaved(PhrasesSavedPayload {
                                        ok: false,
                                        error: err.message.clone(),
                                        conflict_rows: err.conflict_rows,
                                        phrases_count: state.phrases_count,
                                    }),
                                );
                                send_toast(wv, err.message, ToastKind::Error);
                            }
                        }
                    }
                }
            }
            Event::LoopDestroyed => {
                drop(webview.take());
                drop(web_context.take());
                drop(window.take());
            }
            _ => {}
        }
    });
}
