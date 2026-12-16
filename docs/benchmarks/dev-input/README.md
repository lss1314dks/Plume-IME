# 轻羽输入法 M0 对照基线评测语料与操作规则

本目录存放 `docs/developer-input-plan.md` M0 阶段的冻结评测语料，不参与任何词库编译、词频调优或打包发布。

## 1. 语料清单与划分（30% 留出验收）

| 文件 | 总条数 | dev (70%) | holdout (30%) | 用途 |
| :--- | ---: | ---: | ---: | :--- |
| `docs/sentences.tsv` + `docs/sentences-extra.tsv` | 120 | - | 全部回归 | 既有全拼/上下文回归基线 |
| `daily-zh.tsv` | 100 | 70 | 30 | 日常中文（含句末标点、时间、数字与常规对话） |
| `dev-mixed.tsv` | 100 | 70 | 30 | 开发者中英文混输场景 |
| `paths-commands.tsv` | 50 | 35 | 15 | 明确 URL、Windows 盘符路径、IP:端口、命令与标识符 |
| `app-switch.tsv` | 50 | 35 | 15 | 应用语言规则与焦点切换任务 |

> 约束：严禁依据 `holdout` 集调整词库、词频或启发式规则；所有验收报告分列 `dev` 与 `holdout` 汇总。

## 2. 固定操作规则与统计口径

### 2.1 输入评测规则（文本类任务）
1. **初始状态**：每组测试均使用独立临时 `SUYAN_HOME`，从完全相同的干净状态启动，不触碰用户现有词库和系统默认输入法。
2. **设置分组**：
   - `default`（默认设置）：`remember=true, chinese_punctuation=true, fuzzy=false, learning=true, page=5, emoji_picker=true, literal_protection=<随阶段>`
   - `offline`（离线/无学习设置）：`remember=false, chinese_punctuation=true, fuzzy=false, learning=false, page=5, emoji_picker=true, literal_protection=<随阶段>`
3. **选词与回退策略**：
   - 按目标按键序列在中文模式下输入；
   - 首选命中则直接空格/标点确认；
   - 首选错误但正确候选在第一页可见时，按数字键选正确候选（计选词 1 次）；
   - 找不到则退格/取消后分段重输或按 `Shift` 切英文输入后再切回中文（如实计入退格、手动切换与总按键）。
4. **按键计数口径**：
   - 每次物理按键按下计 1 次，**包含修饰键**（例如：按一次 `Shift` 切换中英文计 1 次；输入大写字母 `A` 或需要 `Shift` 的符号 `: ? _ ! @ # $ % ^ & * ( ) + { } | " < > ~` 计 2 次：Shift + 主键）。
   - 分别统计：`total_keys`（总按键）、`manual_switches`（手动切换）、`selections`（选词次数）、`backspaces`（退格次数）、`exact_match`（最终文本精确匹配）、`elapsed_us`（引擎回放耗时）。

### 2.2 应用切换任务规则（`app-switch.tsv`）
- 单独统计，不与文本按键混算。
- 每条任务定义：`settings`（`remember` 与显式 `app_rules`）、初始 `modes.json`（可选）、有序事件流（`focus`、`focus_control`、`blur`、`shift`、`type`、`commit`、`esc`、`reload`、`restart`），并在每个检查点断言有效语言状态（`zh` / `en`）与组合状态。

### 2.3 微软拼音同口径对照协议
- 自动化引擎回放负责候选与按键可复现评测；
- 真实应用（VS Code、Windows Terminal、Chrome、微信、AI 对话框）与微软拼音对照仅在相同 Windows 版本、键盘布局、应用版本和干净初始状态下同口径手工/实机测量，且终端场景**仅核对输入缓冲区，不提交执行**。
- 只在双方可同口径测量时比较可见延迟、CPU 和内存。
