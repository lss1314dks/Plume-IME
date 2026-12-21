# 轻羽输入法 M3 第一批验收报告（M3.1 专业词包 + M3.3 混输本地学习）

依据 [developer-input-plan.md](developer-input-plan.md) 执行 M3 第一批交付：**M3.1 专业领域词包（AI / 前端 / 后端 / 数据库 / 命令行）** 与 **M3.3 混输组合及大小写本地学习**。M3.2（多行模板与斜杠变量展开）留待下一分支推进。

## 1. 构建版本与测试环境

- **构建版本**：Plume IME `0.2.0`（分支 `feat/dev-input-m3-packs-learning`，基于 `main @ a2f22e8`）
- **新增 / 变更模块**：
  - 词包数据：`resources/packs/{ai,frontend,backend,database,cli}.tsv`（共 5 个领域、176 条术语，跨包零别名冲突）
  - 共享核心：`crates/core/src/packs.rs`、`crates/core/src/mixed_learning.rs`、`crates/core/src/lib.rs`
  - 引擎与服务：`crates/engine/src/learning.rs`、`crates/engine/src/mixed.rs`、`crates/engine/src/literal.rs`、`crates/engine/src/lib.rs`、`apps/src/broker.rs`
  - 设置中心：`crates/settings/src/protocol.rs`、`crates/settings/src/main.rs`、`crates/settings/ui/app.js`、`crates/settings/ui/styles.css`
  - 评测工具：`crates/engine/src/bin/dev_baseline.rs`（新增 `--packs off|all`）
- **默认策略**：
  - **5 个领域词包默认全部关闭**（升级后既有排序基线 100% 保持不变）；
  - **混输组合与大小写学习默认开启**（`mixed_learning = true`），独立持久化于 `%LOCALAPPDATA%\SuyanIME\mixed_learning.json`，不修改 `phrases.tsv`、`rime/rime_ice.userdb` 或 `lyshen_personal.txt`。

## 2. 自动化测试与构建结果

| 检查项 | 命令 / 目标 | 结果 |
| :--- | :--- | :--- |
| 全仓单元与集成测试 | `cargo test --workspace --locked` | **51 / 51 通过**（`suyan` 11、`suyan-core` 16、`suyan-engine` 16、`verify` 1、`suyan-settings` 7） |
| 设置页前端语法检查 | `node --check crates/settings/ui/app.js` | **通过（exit 0）** |
| Release 全量构建（x64） | `cargo build --release --locked` | **通过（0 错误）** |
| Release TSF 构建（x86） | `cargo build --release --locked -p suyan-tsf --target i686-pc-windows-msvc` | **通过（0 错误）** |

> 词包与学习核心单测覆盖：跨 5 包零重复别名、别名纯小写规范、`DomainPacks::default()` 全关语义、`normalize_learning_key`、拒绝 URL/盘符路径/IP:端口/纯中文/纯小写无变化/控制字符、原子保存/重载/删除/清空/导出 TSV 往返。

## 3. M3.1 专业词包对照评测（`--packs off` vs `--packs all`）

使用独立空 `SUYAN_HOME`、`build/data`、`patched rime.dll` 与原文保护开启（`--literal on`）对比全关 vs 全开 5 个词包：

| 评测模式 | 词包开关 | 120 句回归（P50/P95） | 日常中文（100） | 开发混输（100 / holdout 30） | 路径命令（50） | 应用切换（50） |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `offline` 分段 | `off` | `100/120`（252/757 µs） | `73/100`（holdout `22/30`） | `71/100`（直输 `99`，首选 `47`） | `50/50` | `50/50` |
| `offline` 分段 | `all` | **`100/120`**（221/580 µs） | **`73/100`**（holdout `22/30`） | `71/100`（直输 `99`，首选 `47`） | **`50/50`** | **`50/50`** |
| `default` 分段 | `off` | `100/120`（206/586 µs） | `62/100`（holdout `20/30`） | `59/100`（直输 `99`，首选 `38`） | `50/50` | `50/50` |
| `default` 分段 | `all` | **`100/120`**（253/753 µs） | **`62/100`**（holdout `20/30`） | `59/100`（直输 `99`，首选 `38`） | **`50/50`** | **`50/50`** |
| `offline` 逐段改选 (`--edit`) | `off` | `100/120`（258/774 µs） | `73/100` | `91/100`（首选 `30`，选词 `127`，holdout `27/30`） | `50/50` | `50/50` |
| `offline` 逐段改选 (`--edit`) | `all` | **`100/120`**（234/613 µs） | **`73/100`** | **`91/100`（首选 `31`，选词 `126`，holdout `27/30`）** | **`50/50`** | **`50/50`** |

- **词条清单与冲突防线**：
  - `ai`（32 词）：`DeepSeek`、`PyTorch`、`LangChain` 等；`llm`/`rag`/`mcp`/`lora`/`qwen`/`gemini` 设为 `secondary`。
  - `frontend`（39 词）：`Next.js`、`Tailwind CSS`、`Vitest` 等；`vite`/`jsx`/`tsx`/`bun`/`pnpm`/`sass`/`less` 设为 `secondary`。
  - `backend`（36 词）：`FastAPI`、`gRPC`、`Kubernetes` 等；`hono`/`caddy`/`fiber`/`jwt`/`cors`/`cdn`/`rest`/`rpc` 设为 `secondary`。
  - `database`（31 词）：`PostgreSQL`、`ClickHouse`、`Drizzle` 等；`mvcc`/`acid`/`wal`/`orm`/`sql` 设为 `secondary`。
  - `cli`（38 词）：`kubectl`、`Terraform`、`ripgrep` 等；`helm`/`wsl`/`tmux`/`fzf`/`jq`/`curl`/`wget`/`brew`/`ninja`/`ruff`/`uv`/`gh`/`choco` 设为 `secondary`。
- **关键改善与零回退**：
  - `MX067`（`把WSL里的环境变量同步一下`）在 `--edit` 模式下由 `first=false, sel=1` 提升为 **`first=true, sel=0`**；
  - 真实引擎集成测试验证 5 词包开启后单词（`DeepSeek`、`Next.js`、`FastAPI`、`ClickHouse`、`kubectl`）与混输（`yongnextjskaifa → 用Next.js开发`）生效，停用后 100% 恢复原基线候选排序；
  - 全部 120 句回归与 100 条日常中文**零首选回退**。
- **失败 / 待续样例**：
  - M0 既有 `dev-mixed` 中未命中条目仍受限于中文同音与长句分段策略（不在本批词包范围）；`MX027`（`Node.js`）因带英文句点需 M2 混输/M3.2 模板或后续专项处理。

## 4. M3.3 混输本地学习验收清单

- [x] **仅学习确认过的组合与大小写**：`Space`/`Enter`/数字选词/Tab 逐段改选最终提交触发学习；`Esc` 取消、URL、盘符路径、IP:端口、纯中文与无变化纯小写词均被严格过滤。
- [x] **重启持久化**：落盘至 `%LOCALAPPDATA%\SuyanIME\mixed_learning.json`（原子 `.tmp` + `rename`），重建引擎/会话重载后 `mycustomvar` 首选置顶 `MyCustomVar`。
- [x] **关闭后不新增且不加权**：设置 `mixed_learning = false` 并重载后，新输入 `IgnoredVar` 不写入记录，历史记录不再置顶加权。
- [x] **删除后不再加权**：调用删除单条（或清空全部）并触发 `ReloadSettings` 后，Broker 线程通过 `reload_mixed_learning` 丢弃内存脏状态并重新加载磁盘文件，不再加权且不被旧内存覆写。
- [x] **升级保留旧短语和个人词库**：集成测试校验 `phrases.tsv` 字节完全不变；全流程不触碰 `rime_ice.userdb` 与 `lyshen_personal.txt`。
- [x] **设置中心完整管理**：支持查看、关键词筛选、单条删除、二次确认清空、导出 TSV（`轻羽混输学习记录.tsv`）与开关控制。

## 5. 未测应用与桌面实测说明

- 本轮完成引擎单元/集成测试、离线回放、JS 语法检查及 x64/x86 Release 编译；**尚未**安装至桌面在真实 `VS Code`、`Windows Terminal`、`Chrome`、`微信` 与 AI 对话框中执行 GUI 手工验收，也未做微软拼音同口径对照。
- 保留系统微软拼音及 `Win + Space` 切回方式。

## 6. 关闭新功能与回退方式

1. **停用领域词包**：打开「轻羽输入法设置」→「词库管理」→「专业领域词包」，逐项关闭对应领域开关（或在 `settings.toml` 将 `[domain_packs]` 下全部字段设为 `false`），即刻恢复原排序基线。
2. **关闭混输本地学习**：打开「轻羽输入法设置」→「输入设置」→「用词习惯」→ 关闭「混输组合与大小写学习」（或在 `settings.toml` 设置 `mixed_learning = false`），随时可在「管理」弹窗中删除单条、导出备份或清空全部记录。
