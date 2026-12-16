# 更新记录 · Changelog

## 0.2.0

- 常驻候选框与 Emoji 弹窗迁移至原生 Win32 + Direct2D/DirectWrite（OPT-09）：采用零 D3D11 软件 `ID2D1DCRenderTarget` + `CreateDIBSection` + `UpdateLayeredWindow` 与懒加载 256 槽位彩色 Emoji 位图图集（保留 `gpui-popup` 编译回退开关）。实测 `suyan-server.exe` 体积由 `14.27 MB` 降至 `2.48 MB`（-82.6%），冷启动至首帧渲染由 `615.62 ms` 提速至 `107.85 ms`（5.71×），纯空闲私有内存由 `67.04 MiB` 降至 `5.02 MiB`（-92.5%），15 s 静置 CPU 为 `0.00000` 核，60–144 Hz 四类场景全满帧且 `input → render` P95 延迟降至 `0.32–0.96 ms`。Migrated the resident candidate and Emoji popups to native Win32 + Direct2D/DirectWrite (`ID2D1DCRenderTarget` + `CreateDIBSection` + `UpdateLayeredWindow` with a 256-slot lazy color-Emoji bitmap atlas, retaining `gpui-popup` as a build fallback). Measured results: `suyan-server.exe` shrinks from 14.27 MB to 2.48 MB (-82.6%), cold-start-to-first-frame improves from 615.62 ms to 107.85 ms (5.71× faster), idle private memory drops from 67.04 MiB to 5.02 MiB (-92.5%), 15 s idle CPU reaches 0.00000 cores, and 60–144 Hz rendering hits 100% coverage with 0.32–0.96 ms P95 `input → render` latency.
- 阶段 1–2 全链路性能优化（OPT-01～OPT-08）：Named Pipe 升级为持久长连接复用与多监听并发（IPC P50 降 5–9×），新增 `librime` `0003` 补丁消除 `learning=true` 热路径扫描尖峰（P99 降 18.3×、Max 降 39.5×），Broker 空闲态改为 0 Hz 按需阻塞休眠，优化候选窗 `PlacedRect` 几何缓存与按刷新率自适应合并窗口，并对 Emoji 目录扁平池化（检索 P50 降 22.6×）与导入词库原地去重（10 万词条加载提速 4.85×）。Completed Phase 1–2 end-to-end performance optimizations (OPT-01–OPT-08): persistent Named Pipe connection reuse (5–9× lower IPC P50), `librime` patch `0003` eliminating `learning=true` latency spikes (18.3× lower P99, 39.5× lower Max), true 0 Hz idle broker sleep, adaptive refresh-rate coalescing with `PlacedRect` geometry caching, flat pooled Emoji catalog search (22.6× faster P50), and in-place dictionary deduplication (4.85× faster 100k-entry loads).
- 新增应用语言规则与开发原文保护（M0/M1）：在既有「按应用记住中英文」基础上新增 4 种规则模式（跟随全局、记住上次、进入时中文、进入时英文），显式规则优先，手动 `Shift` 当前焦点有效且应用内切控件不重置，规则热更新延迟至组合提交或取消后应用，切窗自动清空未提交拼音防止意外上屏；中文模式下自动保护明确 URL、Windows 盘符路径、IP:端口（含裸 IP 路径）与下划线标识符，支持退格撤销识别且不自动执行命令，并为 `npm`/`git`/短命令及驼峰变量名提供原文候选（保留中文选择、回车原文、数字标点与冒号 Emoji 入口）。设置中心「输入设置」新增「应用语言规则」弹窗编辑器与「开发原文保护」一键关闭开关，并配套冻结评测语料与对照基线工具（路径及命令 50 条中文直输 50/50、总按键降 61.8%，应用切换 50/50 通过，120 句回归 100/120 零下降）。Added per-app language rules (`Follow Global`, `Remember Last`, `Force Chinese`, `Force English`) and developer literal protection (M0/M1): explicit rules take precedence, manual `Shift` persists across in-app control switches, rule reloads defer until composition commit/cancel, and window switches clear uncommitted preedit without stray commits. Chinese mode now protects URLs, Windows drive paths, IP:port endpoints, and snake_case identifiers with backspace revert and no accidental command execution, while offering literal candidates for commands (`npm`/`git`) and camelCase identifiers without displacing Chinese choices, numeric punctuation, or the `:` Emoji picker. Includes an App Rules modal editor and a toggle in Settings, plus frozen benchmark corpora and baseline replay tooling (50/50 paths & commands direct match with -61.8% total keys, 50/50 app-switch tasks passed, 100/120 sentence regression unchanged).
- 设置中心界面与窗口体验修复：完善最大化状态同步、Win11 DWM 最大化直角切换与宽屏居中布局，居中自定义短语表头「序号」列，优化侧栏底栏版本号与「检查更新」排布。Refined the Settings Center window and layout: synced maximize state with Win11 DWM square corners and wide-screen centering, centered the `#/序号` column header in the Custom Phrases editor, and polished the sidebar version footer.

[全链路性能审计与原生弹窗验收报告](docs/performance-audit/README.md) · [M0/M1 开发混输验收报告](docs/dev-input-m0-m1-verification.md)

## 0.1.11

- 设置中心重构为独立轻量 WebView2 应用（核心候选框与 Emoji 面板继续保留 GPUI 120 FPS 原生渲染）：拆分出独立 `crates/settings`（`suyan-settings.exe` Release 体积由 12.68 MB 缩减至 2.25 MB），提供定制无边框圆角标题栏、可缩放窗口、浅/深色即时同步、弹簧微动效、自定义下拉菜单、毛玻璃弹窗、自动消失 Toast、系统文件拖放高亮、全新内嵌式「自定义短语」表格编辑器（实时重复简码双向高亮并保留原 `#` 注释），并在关闭窗口时通过 Windows Job Object 立即回收所有关联 WebView2 子进程，零常驻后台。Rebuilt the Settings Center as a standalone lightweight Rust + WebView2 app (`crates/settings`, shrinking `suyan-settings.exe` from 12.68 MB to 2.25 MB while keeping the 120 FPS GPUI candidate popup & Emoji picker untouched), adding a custom frameless titlebar, resizable layout, instant Light/Dark sync, spring micro-interactions, glassmorphic modals, auto-dismissing toasts, OS drag-and-drop highlighting, an inline Custom Phrase Table Editor with live duplicate-shortcut checks and comment preservation, and Windows Job Object teardown that immediately terminates all associated WebView2 child processes on window close.
- 引擎热重载分层与 Emoji 历史管理：分离设置重载与词库重载路径，支持在设置中独立开关「记住常用 Emoji」及一键清空常用表情记录；同时改进自定义短语重复简码行号诊断。Separated settings reload from dictionary reload in the engine, added a toggle and one-click clear for recent Emoji history in Settings, and improved duplicate-shortcut error diagnostics with both conflicting line numbers.
- 候选框边界排版与词库验收增强：按可用工作区尺寸自动折行排列长候选并保持 1–9 选词编号顺序完整可见，补充真实词库候选排名与上屏回归测试。Fixed long candidate layout to wrap cleanly within the monitor work area while preserving 1–9 selection indices, and added real-dictionary ranking/commit regression tests.

## 0.1.10

- 新增应用内检查更新与安装流程：设置中心侧栏底部点击「检查更新」即可查询 GitHub Releases 正式版、自动下载安装包并校验 SHA-256，确认后自动安装并重启输入法服务。Added opt-in in-app update checks from the Settings sidebar footer, querying GitHub Releases, verifying installer SHA-256 digests, and launching the upgrade automatically.

## 0.1.8

- 新增低开销 Emoji 快捷面板与短码输入：中文模式下输入冒号 `:` 弹出原生 GPUI 表情面板（`8×5` 网格分页、多分类切换、最近常用 MRU 本地持久化），支持英文短码（如 `:smile`）与拼音关键词（如 `:xiao`）检索、数字键快选及 `::` 直接输入冒号；设置中心「输入设置」新增「Emoji 快捷面板」开关与 `?` 说明。Added a low-overhead native GPUI Emoji Quick Picker & shortcode input (`:` in Chinese mode) featuring an `8×5` paginated grid, category tabs, persistent MRU history, English shortcode & Pinyin keyword search, `::` literal colon passthrough, and a toggle in Settings.
- 候选框高刷与突发更新优化：解除非激活候选弹窗的 GPUI 默认 30 Hz 限帧（`inactive_frame_interval: None`），新增 7 ms 突发更新合并与独立点击回调序号追踪，避免仅序号变化触发冗余重绘；实测 60/120 次/秒档覆盖率达 100%（帧间隔 P95 分别为 17.52 ms / 9.33 ms），并配套提供压测工具 `scripts/stress-candidate.ps1` 与[第一阶段性能验证报告](docs/performance-candidate-phase1.md)。Lifted GPUI's default 30 Hz inactive-window cap (`inactive_frame_interval: None`) on the candidate popup, added 7 ms burst coalescing and isolated click-serial tracking to eliminate redundant redraws, achieving 100% draw coverage at 60/120 Hz (P95 frame gap 17.52 ms / 9.33 ms), along with `scripts/stress-candidate.ps1` and [performance verification report](docs/performance-candidate-phase1.md).
- 中文半角空格修复与文档优化：修复中文半角模式下未组词时单按空格键无法正常上屏的问题，并将中英文 README 架构图替换为高清晰矢量 SVG。Fixed pressing `Space` while idle in Chinese half-width mode failing to commit a space, and replaced Mermaid diagrams in READMEs with crisp bilingual SVG architecture diagrams.

## 0.1.7

- 品牌更名与图标焕新：正式更名为 **轻羽输入法 · Plume IME**，启用全新羽毛主图标，安装包更名为 `Plume-IME-Setup.exe`；完整保留 TSF 标识、安装 ID 与 `%LOCALAPPDATA%\SuyanIME` 数据目录，支持从 `lyshen拼音` 无损原地升级。Renamed to **Plume IME (轻羽输入法)** with a new feather icon and `Plume-IME-Setup.exe` installer while preserving TSF CLSID, AppId, and user data paths for lossless in-place upgrades.
- 全新重构 GPUI 设置中心与视觉美化：采用四分页双栏布局（输入设置 / 模糊音 / 候选外观 / 词库管理），内置窗口羽毛图标、浅/深色自适应、14～22 px 字体与候选栏实时预览、模糊音总开关与分组记忆、内置自定义短语编辑器与 `?` 说明弹窗。Redesigned the GPUI Settings Center into a 4-tab sidebar UI with an embedded feather icon, live candidate bar preview (14–22 px, light/dark/system), fuzzy master toggle, built-in custom phrase editor, and contextual help dialogs.
- 新增拖拽式多来源词库管理：支持拖放或批量导入 UTF-8 `.txt`/`.tsv` 词库（单文件上限 16 MB，纯文本自动生成拼音，支持 `词条 + Tab + 拼音` 与 Rime 导出格式），按来源独立存档/查看详情/安全删除，并支持一键导出学习记录与去重合并词库。Added drag-and-drop multi-source UTF-8 TXT/TSV dictionary import/export (auto-Pinyin generation, per-source storage & safe deletion, merged export, and Rime learning export).

## 0.1.6

- 根治长句与裸声母尖峰延迟：基于 `rime.pdb` 栈采样定位 `librime 1.18.0` 核心热点，提供两份可独立回退补丁（`Table::Query` 零分配原地回溯 DFS + 长输入 `Syllabifier` 逐顶点支配剪枝）与可复现构建脚本 `scripts/build-librime.ps1`；120 条整句引擎 P95 提速 **7～11×**、180 字母压测峰值耗时从 53～104 ms 降至 **~3 ms**（零超时）。Eliminated long-sentence and bare-initial latency spikes via two minimal, reversible `librime 1.18.0` patches (zero-alloc DFS `Table::Query` + per-vertex dominance pruning in `Syllabifier` for long inputs) and reproducible `scripts/build-librime.ps1`, reducing 180-char stress peaks from 53–104 ms to ~3 ms with zero timeouts.
- 修复冷聚焦超时与状态一致性风险：`Action::Focus` 独立超时预算（500 ms / 600 ms），修复 TSF 超时 `reset()` 漏发 `Action::Blur` 导致的孤儿会话与候选窗残留；Broker 增加周期维护与空候选自动隐藏。Fixed cold-focus 80 ms timeout breaches, missing `Action::Blur` after IPC timeout resets, and idle-only broker maintenance.
- 消除热路径冗余计算与重复渲染：第 0 页复用 `RimeContext.menu`、同页 `Up/Down/Prev` 零引擎查询、模糊音 `exact_rank` 增量同步、`peer::verify` 零堆分配 ASCII 路径校验、TSF 跳过无变化重绘与冗余 `Action::Hide`、GPUI 缓存候选宽度并消除双重刷新。Eliminated duplicate candidate iteration, same-page navigation snapshots, full-string fuzzy `exact_rank` re-parses, redundant TSF rewrites/`Hide` round-trips, and double GPUI refreshes.

[性能优化方案与 0.1.6 验收报告 / Optimization & Verification](docs/performance-optimization-0.1.6.md)

## 0.1.5

- 支持本机微软拼音自学习词表迁移和隔离验证。Added local import and isolated verification of Microsoft Pinyin personal entries.
- 新增 85 个开发词条。Added 85 developer entries covering tools, commands and mixed-language terms.
- 增加整句对比工具，默认保持基础方案。Added sentence comparisons while keeping the baseline ranking enabled.

[验收记录 / Verification](docs/input-verification-0.1.5.md)

## 0.1.4

补充中文词条与中英混输词汇。Expanded Chinese and mixed-language vocabulary.

[验收记录 / Verification](docs/input-verification-0.1.4.md)

## 历史验收 · Earlier reports

[0.1.2](docs/input-verification-0.1.2.md) · [0.1.1](docs/input-verification-0.1.1.md)
