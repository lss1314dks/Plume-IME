#![windows_subsystem = "windows"]
use gpui::{prelude::*, *};
use std::{fs, os::windows::process::CommandExt, path::PathBuf, process::Command};
use suyan::*;
use suyan_core::{Action as Control, Settings, Theme, beside, dictionaries, home, ipc};
#[path = "settings/books.rs"]
mod books;
#[path = "settings/phrases.rs"]
mod phrases;

fn export_learning(path: PathBuf) -> anyhow::Result<String> {
    use std::time::Duration;
    let dir = home().join("rime");
    let restart = ipc::control(Control::Shutdown);
    if restart {
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(50));
            if !ipc::control(Control::Ping) {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(350));
    }
    let result = (|| {
        let status = Command::new(beside("rime_dict_manager.exe"))
            .creation_flags(0x08000000)
            .current_dir(&dir)
            .args(["-e", "rime_ice"])
            .arg(path)
            .output()?;
        anyhow::ensure!(status.status.success(), "词库暂时不可用，请结束试打后再试");
        Ok("已导出学习记录".to_owned())
    })();
    if restart {
        let _ = Command::new(beside("suyan-server.exe")).spawn();
    }
    result
}

const TABS: [&str; 4] = ["输入设置", "模糊音", "候选外观", "词库管理"];
const HELP: [(&str, &str); 6] = [
    (
        "按应用记住中英文",
        "在浏览器用中文，在代码编辑器用英文。切回应用时，自动沿用上次的输入状态。",
    ),
    (
        "中文标点",
        "中文模式下，逗号和句号键输入「，」「。」。关闭后输入半角标点。",
    ),
    (
        "模糊音",
        "开启平翘舌后，输入 zi 也可以找到「知」。准确读音优先。只开启容易混淆的组，可以减少无关候选。",
    ),
    (
        "本地词频学习",
        "常选的词会逐渐排到前面。记录保存在本机，关闭后暂停学习，已有记录保留。",
    ),
    (
        "导入词库",
        "UTF-8 文本，每个文件最多 16 MB。每行一个词，自动生成拼音。多音字可按「词条 + Tab + 拼音」指定读音。支持 Rime 导出文件。按完整拼音匹配，不恢复历史词频。合并导出仅包含已导入词条，学习记录单独导出。",
    ),
    (
        "Emoji 快捷面板",
        "中文模式下输入冒号 : 弹出表情面板，支持英文短码（如 :smile）和拼音关键词（如 :xiao）检索；输入 :: 可直接打出冒号。",
    ),
];
#[derive(Clone, Copy, PartialEq, Debug)]
enum Op {
    Tab(usize),
    Toggle(usize),
    Help(usize),
    CheckUpdate,
    CopyLocation,
    OpenLocation,
    Set(usize, usize),
    Close,
    Reset,
    ConfirmReset,
    ClearEmoji,
    ConfirmClearEmoji,
    Reload,
    Edit,
    Import,
    Export(bool),
    Details(usize),
    Delete(usize),
    ConfirmDelete(usize),
}
use Op::*;
fn learning_location() -> PathBuf {
    home().join("rime").join("rime_ice.userdb")
}
struct Record {
    path: PathBuf,
    name: String,
    date: String,
    count: usize,
    skipped: usize,
    error: String,
}
struct Preferences {
    cfg: Settings,
    page: usize,
    dropdown: Option<usize>,
    focus: FocusHandle,
    dialog: Option<Op>,
    note: String,
    busy: bool,
    records: Vec<Record>,
    phrases: usize,
    revision: u64,
}

fn phrase_count() -> usize {
    fs::read_to_string(home().join("phrases.tsv"))
        .unwrap_or_default()
        .lines()
        .filter_map(suyan_core::parse_phrase)
        .count()
}

fn read_records() -> std::io::Result<Vec<Record>> {
    Ok(dictionaries::load()?.into_iter().map(|(path, d)| Record {
        path,
        name: d.name,
        date: d.date,
        count: d.entries.len(),
        skipped: d.skipped,
        error: d.error,
    }).collect())
}

impl Preferences {
    fn notify_settings(&mut self, cx: &mut Context<Self>) {
        let revision = self.revision;
        cx.spawn(async move |this, cx| {
            let applied = cx.background_executor()
                .spawn(async { ipc::control(Control::ReloadSettings) })
                .await;
            if !applied {
                let _ = this.update(cx, |s, cx| {
                    // A late timeout must not overwrite a newer result.
                    if s.revision == revision {
                        s.note = "已保存，未确认生效，请重新加载或重启输入法".into();
                        cx.notify();
                    }
                });
            }
        }).detach();
    }

    fn files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if !self.busy && !paths.is_empty() {
            self.refresh(Some(paths), true, cx);
        }
    }

    fn refresh(&mut self, paths: Option<Vec<PathBuf>>, apply: bool, cx: &mut Context<Self>) {
        self.busy = true;
        self.revision = self.revision.wrapping_add(1);
        self.note = if paths.is_some() { "正在导入…" } else { "正在加载…" }.into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (mut note, records, count) = cx.background_executor().spawn(async move {
                let mut note = match paths {
                    Some(paths) => books::import(paths).unwrap_or_else(|e| e.to_string()),
                    None => String::new(),
                };
                if apply {
                    if !ipc::control(Control::Reload) {
                        note.push_str(" 未确认生效，请重新加载或重启输入法");
                    } else if note.is_empty() {
                        note = "已应用".into();
                    }
                }
                (note, read_records(), phrase_count())
            }).await;
            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                s.phrases = count;
                match records {
                    Ok(records) => s.records = records,
                    Err(e) => note = format!("读取词库失败：{e}"),
                }
                s.note = note;
                cx.notify();
            });
        }).detach();
    }
    fn run(&mut self, op: Op, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        cx.notify();
        self.dropdown = None;
        self.dialog = None;
        self.note.clear();
        self.revision = self.revision.wrapping_add(1);
        let old = self.cfg.clone();
        let c = &mut self.cfg;
        match op {
            Tab(n) => {
                self.page = n;
                if n == 3 {
                    self.refresh(None, false, cx)
                }
                return;
            }
            Close => return,
            CheckUpdate => {
                let shell = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default())
                    .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
                let result = Command::new(shell)
                    .creation_flags(0x08000000)
                    .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
                    .arg(beside("update.ps1"))
                    .arg(env!("CARGO_PKG_VERSION"))
                    .arg(std::process::id().to_string())
                    .spawn();
                if result.is_err() {
                    self.note = "无法启动更新程序，请从 GitHub Releases 下载新版。".into();
                }
                return;
            }
            CopyLocation | OpenLocation => {
                self.dialog = Some(Help(3));
                let path = learning_location();
                if op == CopyLocation {
                    cx.write_to_clipboard(ClipboardItem::new_string(path.display().to_string()));
                    self.note = "路径已复制".into();
                } else if let Some(dir) = path.ancestors().take(3).find(|p| p.is_dir()) {
                    if Command::new("explorer.exe").arg(dir).spawn().is_err() {
                        self.note = "无法打开文件夹".into();
                    }
                } else {
                    self.note = "尚未生成本地词库".into();
                }
                return;
            }
            Details(_) | Help(_) | Reset | ClearEmoji | Delete(_) => {
                self.dialog = Some(op);
                return;
            }
            ConfirmClearEmoji => {
                match suyan_core::request_emoji_clear(&home().join("emoji_mru.json")) {
                    Ok(()) => {
                        self.note = "已清空 Emoji 记录，重新打开面板后生效".into();
                        self.notify_settings(cx);
                    }
                    Err(e) => self.note = format!("清空 Emoji 记录失败：{e}"),
                }
                return;
            }
            ConfirmReset => *c = Settings::default(),
            Set(0, n) => c.page = n,
            Set(1, n) => c.font = n as u8,
            Set(_, n) => {
                c.theme = match n {
                    1 => Theme::Light,
                    2 => Theme::Dark,
                    _ => Theme::System,
                }
            }
            Toggle(0) => c.remember = !c.remember,
            Toggle(1) => c.chinese_punctuation = !c.chinese_punctuation,
            Toggle(2) => c.learning = !c.learning,
            Toggle(7) => c.emoji_picker = !c.emoji_picker,
            Toggle(8) => c.emoji_history = !c.emoji_history,
            Toggle(3) => c.fuzzy = !c.fuzzy,
            Toggle(_) if !c.fuzzy => return,
            Toggle(4) => c.fuzzy_retroflex = !c.fuzzy_retroflex,
            Toggle(5) => c.fuzzy_nasals = !c.fuzzy_nasals,
            Toggle(6) => c.fuzzy_n_l = !c.fuzzy_n_l,
            Toggle(_) => return,
            Reload | Edit | ConfirmDelete(_) => {
                let result = match op {
                    Edit => phrases::edit(native::handle(w)),
                    ConfirmDelete(n) => fs::remove_file(&self.records[n].path)
                        .map(|_| true)
                        .map_err(Into::into),
                    _ => Ok(true),
                };
                match result {
                    Ok(true) => {
                        self.cfg = Settings::load();
                        self.refresh(None, true, cx);
                    }
                    Err(e) => self.note = e.to_string(),
                    _ => {}
                }
                return;
            }
            Import => {
                let load = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: true,
                    prompt: Some("导入词库".into()),
                });
                self.busy = true;
                cx.spawn(async move |this, cx| {
                    let paths = load.await;
                    let _ = this.update(cx, |s, cx| {
                        s.busy = false;
                        match paths {
                            Ok(Ok(Some(p))) => s.files(p, cx),
                            Ok(Ok(None)) => {}
                            _ => s.note = "无法打开文件选择器".into(),
                        }
                        cx.notify();
                    });
                })
                .detach();
                return;
            }
            Export(learn) => {
                let save = cx.prompt_for_new_path(
                    &home(),
                    Some(if learn {
                        "轻羽学习词库.tsv"
                    } else {
                        "轻羽导入词库.tsv"
                    }),
                );
                self.busy = true;
                self.note = "等待导出…".into();
                cx.spawn(async move |this, cx| {
                    let result = match save.await {
                        Ok(Ok(Some(p))) => cx
                            .background_executor()
                            .spawn(async move {
                                if learn {
                                    export_learning(p)
                                } else {
                                    books::export(p)
                                }
                            })
                            .await
                            .unwrap_or_else(|e| e.to_string()),
                        Ok(Ok(None)) => String::new(),
                        _ => "无法打开保存窗口".into(),
                    };
                    let _ = this.update(cx, |s, cx| {
                        s.busy = false;
                        s.note = result;
                        cx.notify();
                    });
                })
                .detach();
                return;
            }
        }
        if let Err(e) = c.save() {
            self.cfg = old;
            self.note = format!("保存失败：{e}");
        } else {
            self.notify_settings(cx);
        }
    }
}
const BLUE: u32 = 0x1479ed;
fn hint(c: Colors, t: impl Into<SharedString>) -> Div {
    div().text_size(px(12.)).text_color(rgb(c.dim)).child(t.into())
}
const ROW_INSET: f32 = 16.;
fn card(c: Colors) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .border_1()
        .border_color(rgb(c.border))
        .rounded(px(12.))
        .bg(rgb(c.panel))
        .px(px(ROW_INSET))
        .overflow_hidden()
}
fn bar() -> Div {
    div().flex().items_center().gap(px(10.))
}
fn button(cx: &Context<Preferences>, c: Colors, op: Op, label: impl Into<SharedString>) -> Stateful<Div> {
    let primary = matches!(op, Import | ConfirmReset | ConfirmDelete(_) | ConfirmClearEmoji | Tab(_));
    let danger = matches!(op, Delete(_) | ConfirmDelete(_) | ConfirmClearEmoji);
    div()
        .id(ElementId::Name(format!("{op:?}").into()))
        .cursor_pointer()
        .rounded(px(8.))
        .px(px(10.))
        .py(px(6.))
        .text_size(px(13.))
        .when(primary, |b| b.bg(rgb(if danger { 0xd64343 } else { BLUE })))
        .text_color(rgb(if primary {
            0xffffff
        } else if danger {
            0xe04c4c
        } else {
            c.accent
        }))
        .hover(move |b| b.bg(rgb(if primary { 0x126ad0 } else { c.hover })))
        .child(label.into())
        .on_click(cx.listener(move |s, _, w, cx| {
            cx.stop_propagation();
            s.run(op, w, cx)
        }))
}
fn row(
    cx: &Context<Preferences>,
    c: Colors,
    title: &'static str,
    sub: &str,
    op: impl Into<Option<Op>>,
    help: Option<usize>,
    right: impl IntoElement,
) -> Stateful<Div> {
    let op = op.into();
    let mut name = bar().child(title);
    if let Some(i) = help {
        name = name.child(
            button(cx, c, Help(i), "?")
                .font_family("Segoe UI")
                .text_center()
                .size(px(17.))
                .p_0()
                .line_height(px(15.))
                .rounded_full()
                .border_1()
                .border_color(rgb(c.dim))
                .text_color(rgb(c.dim)),
        );
    }
    bar()
        .id(title)
        // Extend the hit area through the card padding without moving the content.
        .mx(px(-ROW_INSET))
        .px(px(ROW_INSET))
        .when(matches!(op, Some(Toggle(0 | 2 | 3 | 4))), |b| {
            b.rounded_t(px(11.))
        })
        .when(matches!(op, Some(Tab(1) | Edit | Toggle(3 | 6))), |b| {
            b.rounded_b(px(11.))
        })
        .h(px(if sub.is_empty() { 58. } else { 72. }))
        .when(op.is_none(), |b| b.opacity(0.50))
        .child(
            div()
                .flex_1()
                .child(name)
                .when(!sub.is_empty(), |b| b.child(hint(c, sub.to_owned()).mt(px(4.)))),
        )
        .child(right)
        .when_some(op, |b, op| {
            b.cursor_pointer()
                .hover(move |b| b.bg(rgb(c.hover)))
                .on_click(cx.listener(move |s, _, w, cx| s.run(op, w, cx)))
        })
}
fn switch(on: bool) -> Div {
    div()
        .w(px(39.))
        .h(px(23.))
        .rounded_full()
        .p(px(3.))
        .bg(rgb(if on { 0x1681fa } else { 0xbfc3cc }))
        .flex()
        .when(on, |b| b.justify_end())
        .child(div().size(px(17.)).rounded_full().bg(rgb(0xffffff)))
}
fn line(c: Colors) -> Div {
    div().h(px(1.)).bg(rgb(c.border))
}
fn heading(c: Colors, t: &'static str) -> Div {
    hint(c, t).mt(px(13.)).font_weight(FontWeight::SEMIBOLD)
}
impl Render for Preferences {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut c = palette(w, &self.cfg);
        let light = c.base == 0xf4f5f6;
        if light {
            c.base = 0xf7f7f9;
            c.panel = 0xffffff;
            c.fg = 0x20232a;
            c.dim = 0x69717e;
            c.accent = 0x146dd4;
            c.border = 0xe6e7eb;
        }
        let cfg = &self.cfg;
        let mut nav = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(202.))
            .py(px(24.))
            .px(px(13.))
            .gap(px(6.))
            .bg(rgb(if light { 0xebedf3 } else { 0x242429 }))
            .border_r_1()
            .border_color(rgb(c.border));
        for (i, t) in TABS.iter().enumerate() {
            let active = self.page == i;
            nav = nav.child(
                bar()
                    .id(("tab", i))
                    .h(px(41.))
                    .px(px(13.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when(active, |b| b.bg(rgb(BLUE)).text_color(rgb(0xffffff)))
                    .when(!active, |b| b.hover(move |v| v.bg(rgb(c.hover))))
                    .child(
                        div()
                            .font_family("Segoe MDL2 Assets")
                            .text_size(px(17.))
                            .child(["\u{e765}", "\u{e767}", "\u{e8d2}", "\u{e8f1}"][i]),
                    )
                    .child(*t)
                    .on_click(cx.listener(move |s, _, w, cx| s.run(Tab(i), w, cx))),
            );
        }
        nav = nav
            .child(div().flex_1())
            .child(button(cx, c, CheckUpdate, "检查更新"))
            .child(hint(c, concat!("轻羽输入法  ·  ", env!("CARGO_PKG_VERSION"))).ml(px(12.)));
        let mut panel = div()
            .id(("panel", self.page))
            .flex_1()
            .h_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .px(px(34.))
            .py(px(24.))
            .gap(px(9.))
            .child(
                div()
                    .text_size(px(24.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(TABS[self.page]),
            )
            .child(hint(
                c,
                [
                    "按 Shift 键，在中文和英文之间切换。",
                    "选出你容易混淆的读音，准确匹配的词仍然优先。",
                    "调整候选栏，预览会随设置实时变化。",
                    "从本机添加词库，按文件查看导入结果。",
                ][self.page],
            ));
        match self.page {
            0 => {
                let state = if cfg.fuzzy {
                    format!("已开启 {} 组    ›", cfg.fuzzy_mask().count_ones())
                } else {
                    "关闭    ›".into()
                };
                panel = panel
                    .child(heading(c, "输入习惯"))
                    .child(
                        card(c)
                            .child(row(
                                cx,
                                c,
                                HELP[0].0,
                                "切回应用时，沿用上次的输入状态",
                                Toggle(0),
                                Some(0),
                                switch(cfg.remember),
                            ))
                            .child(line(c))
                            .child(row(
                                cx,
                                c,
                                "中文标点",
                                "中文模式下使用「，」「。」等标点",
                                Toggle(1),
                                Some(1),
                                switch(cfg.chinese_punctuation),
                            ))
                            .child(line(c))
                            .child(row(
                                cx,
                                c,
                                "Emoji 快捷面板",
                                "中文模式下输入 : 弹出表情面板，支持英文短码与拼音检索",
                                Toggle(7),
                                Some(5),
                                switch(cfg.emoji_picker),
                            ))
                            .child(line(c))
                            .child(row(
                                cx,
                                c,
                                "记住常用 Emoji",
                                "仅保存在本机，关闭后暂停记录和排序，不清空历史",
                                Toggle(8),
                                None,
                                bar().child(button(cx, c, ClearEmoji, "清空记录")).child(switch(cfg.emoji_history)),
                            ))
                            .child(line(c))
                            .child(row(
                                cx,
                                c,
                                "模糊音",
                                "拼音不完全准确时，也能找到读音相近的字",
                                Tab(1),
                                Some(2),
                                div().text_color(rgb(c.accent)).child(state),
                            )),
                    )
                    .child(heading(c, "用词习惯"))
                    .child(
                        card(c)
                            .child(row(
                                cx,
                                c,
                                "本地词频学习",
                                "让常选的词排在前面",
                                Toggle(2),
                                Some(3),
                                switch(cfg.learning),
                            ))
                            .child(line(c))
                            .child(row(
                                cx,
                                c,
                                "自定义短语",
                                "输入简码，快速打出常用内容",
                                Edit,
                                None,
                                div()
                                    .text_color(rgb(c.accent))
                                    .child(format!("{} 条    ›", self.phrases)),
                            )),
                    )
                    .child(div().flex_1())
                    .child(
                        bar()
                            .justify_end()
                            .child(button(cx, c, Reload, "重新加载"))
                            .child(button(cx, c, Reset, "恢复默认设置")),
                    );
            }
            1 => {
                let state = if cfg.fuzzy {
                    if cfg.fuzzy_mask() == 0 {
                        "请选择下方需要启用的读音组".into()
                    } else {
                        format!("已开启 {} 组，关闭后保留选择", cfg.fuzzy_mask().count_ones())
                    }
                } else {
                    "请先打开总开关，再选择下方读音组".into()
                };
                panel = panel
                    .child(heading(c, "总开关"))
                    .child(card(c).child(row(
                        cx,
                        c,
                        "启用模糊音",
                        &state,
                        Toggle(3),
                        Some(2),
                        switch(cfg.fuzzy),
                    )))
                    .child(heading(c, "容易混淆的读音"));
                let mut group = card(c);
                for (i, (name, rule, example, on)) in [
                    (
                        "平翘舌",
                        "z ↔ zh　 c ↔ ch　 s ↔ sh",
                        "输入 zi 也能选「知」zhī",
                        cfg.fuzzy_retroflex,
                    ),
                    (
                        "前后鼻音",
                        "an ↔ ang　 en ↔ eng　 in ↔ ing",
                        "输入 jin 也能选「京」jīng",
                        cfg.fuzzy_nasals,
                    ),
                    ("鼻音和边音", "n ↔ l", "输入 nan 也能选「蓝」lán", cfg.fuzzy_n_l),
                ]
                .into_iter()
                .enumerate()
                {
                    if i > 0 {
                        group = group.child(line(c));
                    }
                    group = group.child(row(
                        cx,
                        c,
                        name,
                        rule,
                        cfg.fuzzy.then_some(Toggle(i + 4)),
                        None,
                        bar()
                            .child(
                                hint(c, example)
                                    .text_color(rgb(c.accent))
                                    .bg(rgb(c.active))
                                    .rounded(px(6.))
                                    .p(px(7.)),
                            )
                            .child(switch(on)),
                    ));
                }
                panel = panel
                    .child(group)
                    .child(hint(c, "建议只开启常混淆的组，以减少无关候选。").mt(px(10.)));
            }
            2 => {
                let mut group = card(c);
                let theme = match cfg.theme {
                    Theme::System => 0,
                    Theme::Light => 1,
                    Theme::Dark => 2,
                };
                for (i, (title, values, current)) in [
                    ("每页候选", &[5usize, 6, 7, 8, 9][..], cfg.page),
                    ("文字大小", &[14, 16, 18, 20, 22], usize::from(cfg.font)),
                    ("颜色", &[0, 1, 2], theme),
                ]
                .into_iter()
                .enumerate()
                {
                    if i > 0 {
                        group = group.child(line(c));
                    }
                    let label = |v: usize| match i {
                        0 => format!("{v} 个"),
                        1 => format!("{v} px"),
                        _ => ["跟随系统", "浅色", "深色"][v].to_owned(),
                    };
                    let open = self.dropdown == Some(i);
                    let control = bar()
                        .id(("dropdown", i))
                        .size_full()
                        .justify_between()
                        .px(px(12.))
                        .rounded(px(7.))
                        .bg(rgb(c.base))
                        .border_1()
                        .border_color(rgb(if open { BLUE } else { c.border }))
                        .cursor_pointer()
                        .hover(move |b| b.bg(rgb(c.hover)))
                        .child(label(current))
                        .child(
                            div()
                                .font_family("Segoe MDL2 Assets")
                                .text_size(px(11.))
                                .child(if open { "\u{e70e}" } else { "\u{e70d}" }),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |s, _, w, cx| {
                                s.dropdown = if open { None } else { Some(i) };
                                s.focus.focus(w, cx);
                                cx.notify();
                            }),
                        );
                    let mut field = div().relative().w(px(132.)).h(px(34.)).child(control);
                    if open {
                        let mut menu = div()
                            .absolute()
                            .top(px(38.))
                            .right_0()
                            .w(px(132.))
                            .flex()
                            .flex_col()
                            .p(px(4.))
                            .rounded(px(9.))
                            .shadow_lg()
                            .border_1()
                            .border_color(rgb(c.border))
                            .bg(rgb(c.panel))
                            .occlude()
                            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                                s.dropdown = None;
                                cx.notify();
                            }));
                        for &v in values {
                            let selected = v == current;
                            menu = menu.child(
                                bar()
                                    .id(("option", i * 100 + v))
                                    .justify_between()
                                    .px(px(9.))
                                    .h(px(32.))
                                    .rounded(px(5.))
                                    .when(selected, |b| b.bg(rgb(c.active)).text_color(rgb(c.accent)))
                                    .hover(move |b| b.bg(rgb(BLUE)).text_color(rgb(0xffffff)))
                                    .cursor_pointer()
                                    .child(label(v))
                                    .when(selected, |b| {
                                        b.child(
                                            div()
                                                .font_family("Segoe MDL2 Assets")
                                                .text_size(px(12.))
                                                .child("\u{e73e}"),
                                        )
                                    })
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        if selected {
                                            s.dropdown = None;
                                            cx.notify()
                                        } else {
                                            s.run(Set(i, v), w, cx)
                                        }
                                    })),
                            );
                        }
                        field = field.child(deferred(menu));
                    }
                    group = group.child(bar().h(px(58.)).justify_between().child(title).child(field));
                }
                let frame = suyan_core::Frame {
                    choices: "是时事市十使试式师"
                        .chars()
                        .take(cfg.page)
                        .map(|x| x.to_string())
                        .collect(),
                    ..Default::default()
                };
                panel = panel
                    .child(heading(c, "候选栏"))
                    .child(group)
                    .child(heading(c, "效果预览"))
                    .child(
                        card(c)
                            .py(px(18.))
                            .child(div().text_size(px(cfg.font as f32)).child("shi"))
                            .child(candidates(&frame, cfg.font as f32, c,
                                &measure_candidates(w, &frame, cfg.font as f32, (560., 160.)), |_, _, _| {})),
                    );
            }
            _ => {
                let drop = bar()
                    .id("files")
                    .p(px(18.))
                    .rounded(px(12.))
                    .bg(rgb(c.active))
                    .border_1()
                    .border_color(rgb(c.border))
                    .child(
                        div()
                            .font_family("Segoe MDL2 Assets")
                            .text_size(px(22.))
                            .text_color(rgb(c.accent))
                            .child("\u{e898}"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(
                                bar()
                                    .child("拖放词库文件到这里")
                                    .child(button(cx, c, Help(4), "?")),
                            )
                            .child(hint(c, "支持 TXT、TSV，可一次选择多个文件")),
                    )
                    .child(button(cx, c, Import, "选择文件"))
                    .on_drop(cx.listener(|s, p: &ExternalPaths, _, cx| s.files(p.paths().to_vec(), cx)));
                panel = panel.child(drop.mt(px(13.))).child(
                    bar()
                        .mt(px(10.))
                        .child(div().flex_1().child(format!("导入记录 · {}", self.records.len())))
                        .child(button(cx, c, Export(true), "导出学习记录"))
                        .child(button(cx, c, Export(false), "导出合并词库")),
                );
                let mut group = card(c);
                if self.records.is_empty() {
                    group = group.child(hint(c, "暂无记录，选择文件后可在这里查看导入情况。").py(px(26.)));
                }
                for (i, r) in self.records.iter().enumerate() {
                    if i > 0 {
                        group = group.child(line(c));
                    }
                    group = group.child(
                        bar()
                            .h(px(72.))
                            .child(
                                div()
                                    .font_family("Segoe MDL2 Assets")
                                    .text_color(rgb(c.accent))
                                    .text_size(px(20.))
                                    .child("\u{e8f1}"),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().truncate().child(r.name.clone()))
                                    .child(hint(c, format!("{}  ·  {} 条", r.date, r.count))),
                            )
                            .child(if r.count > 0 {
                                hint(c, "已导入").text_color(rgb(0x259975))
                            } else {
                                hint(c, "未导入").text_color(rgb(0xe46a39))
                            })
                            .child(button(cx, c, Details(i), "详情"))
                            .child(button(cx, c, Delete(i), "删除")),
                    );
                }
                panel = panel.child(group);
            }
        }
        let mut root = div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" && s.dropdown.take().is_some() {
                    cx.notify();
                }
            }))
            .relative()
            .size_full()
            .flex()
            .font_family(FAMILY)
            .text_size(px(14.))
            .bg(rgb(c.base))
            .text_color(rgb(c.fg))
            .child(nav)
            .child(panel);
        if !self.note.is_empty() && self.dialog.is_none() {
            root = root.child(
                div()
                    .absolute()
                    .bottom(px(18.))
                    .left(px(225.))
                    .max_w(px(375.))
                    .p(px(9.))
                    .rounded(px(8.))
                    .bg(rgb(0x242933))
                    .text_color(rgb(0xffffff))
                    .text_size(px(12.))
                    .child(self.note.clone()),
            );
        }
        if let Some(op) = self.dialog {
            let mut dialog = card(c).w(px(400.)).p(px(24.)).gap(px(16.)).shadow_lg();
            let (title, body, confirm) = match op {
                Help(i) => (HELP[i].0, HELP[i].1.to_owned(), None),
                Reset => (
                    "恢复默认设置？",
                    "输入习惯、模糊音和候选外观将恢复默认值。词库和自定义短语会保留。".into(),
                    Some((ConfirmReset, "恢复默认")),
                ),
                ClearEmoji => (
                    "清空常用 Emoji 记录？",
                    "清空后无法恢复。不会影响本地词频学习或导入的词库。".into(),
                    Some((ConfirmClearEmoji, "清空记录")),
                ),
                Delete(i) => (
                    "删除这条导入记录？",
                    format!(
                        "{}\n将移除此来源的 {} 条词条，其他词库和原文件不受影响。",
                        self.records[i].name, self.records[i].count
                    ),
                    Some((ConfirmDelete(i), "删除")),
                ),
                Details(i) => {
                    let r = &self.records[i];
                    (
                        "导入详情",
                        format!(
                            "{}\n{}\n已导入 {} 条，跳过 {} 行。\n{}",
                            r.name,
                            r.date,
                            r.count,
                            r.skipped,
                            if r.error.is_empty() {
                                "文件内重复或格式无效的行会跳过。"
                            } else {
                                &r.error
                            }
                        ),
                        None,
                    )
                }
                _ => unreachable!(),
            };
            dialog = dialog.child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(18.))
                    .child(title),
            );
            dialog = dialog.child(div().line_height(px(25.)).child(body));
            let mut actions = bar();
            if op == Help(3) {
                let path = learning_location();
                let label = if self.note.is_empty() {
                    if path.is_dir() {
                        "词频保存位置"
                    } else {
                        "词频保存位置 · 尚未生成"
                    }
                } else {
                    self.note.as_str()
                };
                dialog = dialog.w(px(460.)).child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .bg(rgb(c.base))
                        .rounded(px(8.))
                        .p(px(12.))
                        .child(hint(c, label.to_owned()))
                        .child(
                            div()
                                .font_family("Segoe UI")
                                .text_size(px(13.))
                                .line_height(px(20.))
                                .child(path.display().to_string().replace('\\', "\\\u{200b}")),
                        ),
                );
                actions = actions
                    .child(button(cx, c, OpenLocation, "打开文件夹"))
                    .child(button(cx, c, CopyLocation, "复制路径"))
                    .child(div().flex_1());
            }
            actions = actions.justify_end().child(button(
                cx,
                c,
                Close,
                if confirm.is_some() { "取消" } else { "知道了" },
            ));
            if let Some((cmd, label)) = confirm {
                actions = actions.child(button(cx, c, cmd, label));
            }
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .bg(rgba(0x17203344))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(dialog.child(actions)),
            );
        }
        root
    }
}
fn main() {
    desktop("轻羽输入法设置", 900., 625., |w, cx| {
        phrases::icon(native::handle(w));
        cx.new(|cx| {
            Preferences {
                cfg: Settings::load(),
                page: 0,
                dropdown: None,
                focus: cx.focus_handle(),
                dialog: None,
                note: String::new(),
                busy: false,
                records: vec![],
                phrases: phrase_count(),
                revision: 0,
            }
        })
    });
}
