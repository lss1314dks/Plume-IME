# M3.2 验证报告｜多行模板、变量与安全斜杠触发

- **分支**：`feat/dev-input-m3-templates`（基于 `main` `285cee6`）
- **日期**：2026-12-21
- **环境**：Windows / x86_64 & i686 MSVC / `rime-patched` / 隔离临时 `SUYAN_HOME`

## 1. 交付内容

1. **核心模板与变量模块**（[crates/core/src/templates.rs](file:///d:/Program/Project/claudeCode/codex/suyan-ime/crates/core/src/templates.rs)、[crates/core/src/lib.rs](file:///d:/Program/Project/claudeCode/codex/suyan-ime/crates/core/src/lib.rs)）
   - 复用 `phrases.tsv`，向后兼容旧版单行短语、`#` 注释以及包含反斜杠的 Windows 路径（如 `C:\new\path.txt`）。
   - 多行或含 Tab / `ml:` 前缀的条目无损编码为单行 `ml:...` 记录（支持 `\\`、`\\n`、`\\t` 转义），单条上限 `4096` 字节。
   - 支持传统纯字母简码（≤180 字节）和 `/模板码`（字母开头，允许字母/数字/`_`/`-`，≤64 字节）。
   - 支持动态变量：`{{date}}`（`YYYY-MM-DD`）、`{{time}}`（`HH:MM`）、`{{datetime}}`（`YYYY-MM-DD HH:MM`）、`{{year}}`（`YYYY`）、`{{cursor}}`（首个出现位置记录 UTF-16 光标偏移 `Frame.commit_caret`）、`{{clipboard}}`（仅用户确认插入时按需读取，预览绝不读剪贴板，去 `\0`、归一化换行、截断至 `4096` 字节）。
   - 新增 `Settings.slash_templates`（默认 `true`，兼容旧 `settings.toml`）、`Frame.commit_caret: Option<i32>`（`serde` 默认 `None` 且跳过空值序列化）、`Key::PathSlash`。
   - 新增 `is_terminal_app(app)` 终端宿主识别。

2. **引擎斜杠会话、预览与 Broker 上下文**（[crates/engine/src/templates.rs](file:///d:/Program/Project/claudeCode/codex/suyan-ime/crates/engine/src/templates.rs)、[crates/engine/src/lib.rs](file:///d:/Program/Project/claudeCode/codex/suyan-ime/crates/engine/src/lib.rs)、[crates/engine/src/literal.rs](file:///d:/Program/Project/claudeCode/codex/suyan-ime/crates/engine/src/literal.rs)、[apps/src/broker.rs](file:///d:/Program/Project/claudeCode/codex/suyan-ime/apps/src/broker.rs)）
   - 候选栏保持单行布局：模板预览将换行折叠为 ` ↵ `，`{{cursor}}` 显示为 `│`，`{{clipboard}}` 显示为 `[剪贴板]`。
   - 确认策略：空格、数字或点击确认展开；**回车保留原样 `/文本`**；Esc 取消；裸 `/` + 空格提交 `"/ "`；`//` 提交 `"//"`；未匹配模板（如 `/helpx`）隐藏候选框并按原文透传。
   - 安全保护：终端应用、`Key::PathSlash`、IPv4/端口后 `/`、以及 `/usr/local/bin` 等路径上下文均禁止触发斜杠模板展开；模板确认不污染 `mixed_learning.json`。
   - Broker 在 `Focus` / `FocusControl` 时向 `Session` 传入当前应用路径并在回池时清空。

3. **TSF 光标定位与路径保护**（[platforms/tsf/src/edit.rs](file:///d:/Program/Project/claudeCode/codex/suyan-ime/platforms/tsf/src/edit.rs)）
   - `preceded_by_path_char` 检查光标前 1 个 UTF-16 字符，避免路径或标识符中的 `/` 进入斜杠模板模式。
   - `Edit_Impl::write` 支持按 `commit_caret` 将最终光标定位到 `{{cursor}}` 偏移处（兼容独立插入与组合态结束两种分支）。

4. **复用自定义短语编辑器与设置界面**（[crates/settings/src/phrases.rs](file:///d:/Program/Project/claudeCode/codex/suyan-ime/crates/settings/src/phrases.rs)、[crates/settings/src/protocol.rs](file:///d:/Program/Project/claudeCode/codex/suyan-ime/crates/settings/src/protocol.rs)、[crates/settings/ui/app.js](file:///d:/Program/Project/claudeCode/codex/suyan-ime/crates/settings/ui/app.js)、[crates/settings/ui/styles.css](file:///d:/Program/Project/claudeCode/codex/suyan-ime/crates/settings/ui/styles.css)）
   - 直接在既有「自定义短语」弹窗内升级：多行 `<textarea>`（`Enter` 换行、`Ctrl+Enter` 新增行）、变量快捷插入栏、示例模板按钮、单行候选栏预览 + 多行展开预览（含剪贴板变量提示徽标，不主动读取剪贴板）。
   - 输入设置「用词习惯」新增「斜杠模板触发」开关与帮助说明。

## 2. 验证结果

### 自动化测试与构建
| 检查项 | 结果 |
| :--- | :--- |
| `node --check crates\settings\ui\app.js` | 通过（exit 0） |
| `cargo test --workspace --locked` | **55/55 通过**（`suyan` 11、`suyan-core` 20、`suyan-engine` 16、`verify` 1、`suyan-settings` 7） |
| `cargo build --release --locked` (x64) | 通过（0 错误，仅既有 LNK4104 链接提示） |
| `cargo build --release --locked -p suyan-tsf --target i686-pc-windows-msvc` (x86) | 通过（0 错误） |

### 离线基线回归（`dev_baseline.exe --profile offline --literal on --packs off`）
| 基准集 | 结果 | 对比基线 |
| :--- | :--- | :--- |
| 120 句回归（`sentences.tsv` + `sentences-extra.tsv`） | **100/120**（p50=400µs, p95=1341µs, p99=2373µs） | 零回退（100/120） |
| `daily-zh`（100 条） | **73/100**（dev 51/70, holdout 22/30） | 零回退（73/100） |
| `dev-mixed`（100 条，分段） | exact **71/100**，direct **99/100**，first **47/100** | 正常 |
| `paths-commands`（50 条） | **50/50**（dev 35/35, holdout 15/15） | 零回退（50/50） |
| `app-switch`（50 条） | **50/50**（dev 35/35, holdout 15/15） | 零回退（50/50） |

### 安全与关闭方式
- 在「设置 → 输入设置 → 用词习惯 → 斜杠模板触发」关闭开关，即可立即停用 `/` 模板触发；关闭后不影响字母简码多行短语。
- 终端宿主（Windows Terminal、wt、cmd、PowerShell、pwsh、Alacritty、WezTerm、git-bash、WSL 等）及路径上下文默认屏蔽斜杠展开。

### 未测项 / 后续建议
- 本次完成了引擎、TSF 代码路径及 x64/x86 Release 编译验证；真实宿主应用（VS Code、Windows Terminal、Chrome、微信、RichEdit `host.exe`）中的 `{{cursor}}` 光标回跳与实际剪贴板读取建议在打包安装后做人工冒烟验收。
- 注：外部工作区未提交变更（`Cargo.toml`、`crates/core/src/ipc.rs`、`crates/core/src/ipc/` 等）全程未改动、未暂存。

## 3. 缓存清理记录
- 已清理 `.cache/` 下历史基准/评测临时目录与散落日志、截图、临时脚本，以及 `%TEMP%` 下的 `suyan-*` 测试临时目录，共移除 **212 项**，释放 **38.34 MB**。
- 构建依赖核验完整：`.cache\rime-patched\dist\lib\rime.dll`、`.cache\inno\ISCC.exe`、`build\data\build\suyan.prism.bin` 均保留完好。
