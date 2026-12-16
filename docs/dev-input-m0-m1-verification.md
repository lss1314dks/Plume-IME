# 轻羽输入法 M0 + M1 阶段验收报告（对照基线、应用语言规则与原文保护）

依据 [developer-input-plan.md](developer-input-plan.md) 执行 M0（建立对照基线）与 M1（应用语言规则与原文保护）阶段交付，按引擎回放、RichEdit 宿主与真实应用分开记录。

## 1. 固定构建与测试环境

- **构建版本**：Plume IME `0.1.11`（分支 `feat/dev-input-m0-m1`，基线提交 `b91c5a2`）
- **操作系统**：Windows 10 Pro 26H2（Build `26300.10251`）
- **微软拼音版本**：`10.0.26100.9818`（`ChsIME.exe`，系统保留且未更改默认输入法）
- **键盘布局**：`zh-Hans-CN`（微软拼音 + 轻羽输入法） / `en-US`（`0409:00000409`）
- **学习与词库隔离**：每组评测均使用独立临时 `SUYAN_HOME`，不触碰用户现有个人词库、短语和系统默认输入法；默认设置组（`learning=true, remember=true`）与离线设置组（`learning=false, remember=false`）均从完全相同的初始状态启动。
- **检测到的本机应用**：
  - VS Code：`D:\Program\codeIDE\VsCode\Microsoft VS Code\bin\code.cmd`
  - Windows Terminal：`C:\Users\lishishen\AppData\Local\Microsoft\WindowsApps\wt.exe`
  - Chrome：`C:\Program Files\Google\Chrome\Application\chrome.exe`
  - 微信：本机未检测到默认安装路径

## 2. 自动化构建与测试结果

| 检查项 | 命令 / 目标 | 结果 |
| :--- | :--- | :--- |
| 单元与集成测试（Core / Engine / Settings / TSF） | `cargo test --locked -p suyan-core -p suyan-engine -p suyan-settings -p suyan-tsf` | **33 / 33 通过**（`suyan-core` 10、`suyan-engine` 15、`verify` 1、`suyan-settings` 7） |
| Broker 后端编译检查 | `cargo check --locked -p suyan --no-default-features --features gpui-popup` | **通过（0 错误）** |
| Release 全量构建（x64 + x86） | `suyan-core`, `suyan-engine`, `suyan-settings`, `suyan-tsf` (x64 & i686), `suyan` (`gpui-popup`) | **全部通过** |
| 设置页前端语法检查 | `node --check crates/settings/ui/app.js` | **通过（exit 0）** |
| 既有 120 句回归（`verify.exe --bench`） | `docs/sentences.tsv` (80) + `docs/sentences-extra.tsv` (40) | **100 / 120 首选命中**（与 0.1.5 基线完全一致，P50 233–238 µs，P95 577–750 µs） |

> 说明：工作区存在外部并行进行的 `apps/` 原生弹窗未完成修改（`apps/src/popup/mod.rs` 尚未提交），为避免覆盖他人工作，本次验证通过 `--no-default-features --features gpui-popup` 独立验证 `apps/src/broker.rs` 编译，并未修改或提交上述外部改动文件。

## 3. 引擎回放对照结果（M0 基线 vs M1 新版）

复测命令：`powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\dev-input-baseline.ps1`
语料目录：[docs/benchmarks/dev-input/](benchmarks/dev-input/README.md)（全部按 70% `dev` / 30% `holdout` 划分，未依据 `holdout` 调词频；总按键包含修饰键）。

### 3.1 默认设置组（`profile=default`，`learning=true, remember=true, page=5`）

| 场景集 | 划分 | 条数 | M0 直输/精确 | M1 直输/精确 | M0 总按键 | M1 总按键 | M0 手动切换 | M1 手动切换 | M0 退格 | M1 退格 |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 既有回归集 | all | 120 | 100 / 120 | **100 / 120** | — | — | 0 | 0 | 0 | 0 |
| 日常中文 (`daily-zh`) | all | 100 | 62 / 100 | **62 / 100** | 5031 | 5031 | 0 | 0 | 0 | 0 |
| 日常中文 (`daily-zh`) | holdout | 30 | 20 / 30 | **20 / 30** | 1486 | 1486 | 0 | 0 | 0 | 0 |
| 开发混输 (`dev-mixed`) | all | 100 | 93 / 100 (直输) | **99 / 100 (直输)** | 4781 | **4626** | 14 | **2** | 78 | **6** |
| 开发混输 (`dev-mixed`) | holdout | 30 | 28 / 30 (直输) | **30 / 30 (直输)** | 1609 | **1554** | 4 | **0** | 26 | **0** |
| 路径及命令 (`paths-commands`) | all | 50 | 16 / 50 (直输) | **50 / 50 (直输)** | 3501 | **1339 (-61.8%)** | 68 | **0** | 982 | **0** |
| 路径及命令 (`paths-commands`) | holdout | 15 | 5 / 15 (直输) | **15 / 15 (直输)** | 1034 | **405 (-60.8%)** | 20 | **0** | 286 | **0** |
| 应用切换任务 (`app-switch`) | all (35+15) | 50 | — | **50 / 50 通过** | — | 28 (任务内显式 Shift) | — | 28 | — | 0 |

### 3.2 离线设置组（`profile=offline`，`learning=false, remember=false, page=5`）

| 场景集 | 划分 | 条数 | M0 直输/精确 | M1 直输/精确 | M0 总按键 | M1 总按键 | M0 手动切换 | M1 手动切换 | M0 退格 | M1 退格 |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 既有回归集 | all | 120 | 100 / 120 | **100 / 120** | — | — | 0 | 0 | 0 | 0 |
| 日常中文 (`daily-zh`) | all | 100 | 72 / 100 | **72 / 100** | 4620 | 4620 | 0 | 0 | 0 | 0 |
| 日常中文 (`daily-zh`) | holdout | 30 | 22 / 30 | **22 / 30** | 1401 | 1401 | 0 | 0 | 0 | 0 |
| 开发混输 (`dev-mixed`) | all | 100 | 93 / 100 (直输) | **99 / 100 (直输)** | 4528 | **4373** | 14 | **2** | 78 | **6** |
| 开发混输 (`dev-mixed`) | holdout | 30 | 28 / 30 (直输) | **30 / 30 (直输)** | 1489 | **1434** | 4 | **0** | 26 | **0** |
| 路径及命令 (`paths-commands`) | all | 50 | 16 / 50 (直输) | **50 / 50 (直输)** | 3500 | **1339 (-61.7%)** | 68 | **0** | 981 | **0** |
| 路径及命令 (`paths-commands`) | holdout | 15 | 5 / 15 (直输) | **15 / 15 (直输)** | 1034 | **405 (-60.8%)** | 20 | **0** | 286 | **0** |
| 应用切换任务 (`app-switch`) | all (35+15) | 50 | — | **50 / 50 通过** | — | 28 (任务内显式 Shift) | — | 28 | — | 0 |

### 3.3 失败与边界样例记录

1. **M1 原文保护边界样例**：
   - `MX027`（`dev-mixed` / `dev`）：`这个Node.js进程内存涨得很快` 中 `Node.js` 含英文句点 `.`。M1 按计划严格保守，仅保护明确 URL（`http:`/`https:`/`www.` 等）、盘符路径、IP:端口与下划线/驼峰标识符，不把一般“词+点”当原文保护，以保证中文句末句号（如 `nihao.` → `你好。`）零误伤。该类术语留待 M2 混输术语表处理。
   - `ZH057`（`daily-zh` / `dev`）：`圆周率约等于3.14。` 实际输出 `圆周率约等于3.14.`。这是既有的数字后标点半角规则（`3.14` 末尾数字 `4` 紧跟 `.` 输出半角 `.`），M1 严格遵守“优先尊重已有数字标点规则”，未改变旧行为。
2. **整句全拼自动回放样例**：
   - `daily-zh` 自动回放器对长整句在首 5 页未找到整句匹配时，会按前段选词继续拼写，受 Rime 默认 `page=5` 候选深度影响，默认组 62/100、离线组 72/100，**M0 与 M1 完全一致（零回归）**。

## 4. M1 专项验收覆盖清单

- [x] **4 种应用语言模式**：`follow_global`（跟随全局）、`remember_last`（记住上次）、`force_chinese`（进入时中文）、`force_english`（进入时英文），应用显式规则优先（完整路径 > 进程名 > 无 `.exe` 名称），未配置应用沿用旧 `remember` 设置。
- [x] **焦点与控件切换语义**：手动 `Shift` 在当前焦点期间有效；应用内切换控件（`FocusControl` / `BlurControl`）不重复重置；窗口往返、重启持久化、删除规则、升级旧 `settings.toml` 与 `modes.json` 全部通过（50/50 应用切换任务 + `suyan-core` 单测）。
- [x] **组合边界保护**：组合中热更新语言规则延迟至提交（`Space`/`Enter`）或取消（`Esc`）后生效；TSF 切窗 `Finish` 清空未提交组合文本后再结束组合，避免未提交拼音意外上屏。
- [x] **原文保护与兼容**：覆盖 URL（`http/https/ftp/ftps/ws/wss/file/ssh/mailto/www.`）、Windows 盘符路径（`C:\...` / `D:/...`）、IP 与端口（含 `localhost:port` 与 `127.0.0.1:8080/path`）、下划线与驼峰变量名、歧义命令（`npm`/`git`/`ts`/`ls`/`rm` 等提供原文候选且保留中文选择与回车原文）；覆盖退格撤销识别、已选中文前缀优先、中文句末标点、时间 `12:30`、小数 `3.14`、冒号表情入口，且按 `Enter` 时 `eaten=true` 不自动执行命令。

## 5. RichEdit 宿主与真实应用记录（与引擎结果分开记录）

- **RichEdit 宿主验收代码（`platforms/tsf/src/bin/host/acceptance.rs`）**：已补充 M1 URL、盘符路径、IP:端口、IP:端口+路径、下划线变量+中文句号、中文句末标点、双冒号表情与退格撤销识别用例，x64 与 x86 Release 均已编译通过；本次未覆盖安装本机注册的 `suyan_tsf.dll`，待安装本版本后可执行 `host.exe --acceptance` 复核。
- **真实桌面应用与微软拼音手工对照（未测应用清单）**：
  - `VS Code`：待安装后实测（应用规则强制英文、应用内切面板、URL/路径输入）
  - `Windows Terminal`：待安装后实测（**仅核对输入缓冲区，不提交执行**）
  - `Chrome` & AI 对话框：待安装后实测（中英文混输、URL 原文保护、冒号 Emoji）
  - `微信`：本机未安装，待在已安装微信的环境复测
  - `微软拼音`（`10.0.26100.9818`）：已保留系统配置与切回方式（`Win + Space`），未做真实 GUI 同口径实测，本文不宣称相对微软拼音领先。

## 6. 关闭新功能与回退方式

1. **关闭原文保护**：打开「轻羽输入法设置」→「输入设置」→ 关闭「开发原文保护」（或在 `%LOCALAPPDATA%\SuyanIME\settings.toml` 中设置 `literal_protection = false`），保存后即时恢复旧版标点与候选行为。
2. **关闭应用语言规则**：打开「轻羽输入法设置」→「输入设置」→「应用语言规则」，删除全部规则并保存（或在 `settings.toml` 中清空 `app_rules = []`），即完全回退至旧版「按应用记住中英文」开关逻辑。
3. **切回微软拼音**：保留系统微软拼音不变，随时使用 `Win + Space` 切回。
