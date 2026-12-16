# 06 · 性能回归验收、防退化门禁与实机补充测试计划

## 一、如何证明每一项优化真正有效（量化验收标准）

任何优化合入主干前，必须在**同机、静默后台、隔离 `SUYAN_HOME`、Release 构建（`opt-level=2`）**下，使用同一份基准工具执行 **3～5 轮** A/B 对照，同时通过以下“性能红线 + 质量红线”双重门禁：

### 1.1 正确性与零退化硬红线（一票否决）
- `cargo test --locked --release --workspace --lib --bins -- --test-threads=1` 全部通过；
- 120 条公开整句（`docs/sentences.tsv` + `docs/sentences-extra.tsv`）：首选命中 **`>= 100/120`**，且提交一致 `100/100`；
- 85 条开发术语（`dev_tools.dict.yaml`）：首选与提交 **`85/85`**；
- 184 条中英混输（`dev_mixed.dict.yaml`）：前 8 位可见与提交 **`184/184`**（首选 `>= 178/184`）；
- 模糊音掩码 `0..7` 与经典短简拼（`nh`、`zg`、`zgc`、`bjdx`、`beijdx`、`bjdaxue`、`gaq`）与优化前基线 **0 候选差异**；
- `probe --check-expired-session`、`probe --stress`（100,008 次请求）0 失败、0 丢字、0 乱序；
- 双架构构建（x64 + `i686-pc-windows-msvc` x86 TSF DLL）零错误，官方原版 `rime_dict_manager.exe` 可正常加载 `rime.dll`。

### 1.2 分项优化量化验收门槛

| 优化项 | 核心验收指标 | 当前基线（本次实测） | 验收通过门槛 |
| :--- | :--- | :--- | :--- |
| **OPT-01**（`SetWindowPos` 分级） | `moving` 60 Hz `place` P95 / CPU 核数；120 Hz 覆盖率 | `6.22 ms` / `0.511` 核 / `97.5%` | `place` P95 `< 2.5 ms`（或仅位移时 `< 0.5 ms`）；CPU 降 `>= 30%`；120 Hz 覆盖率 `>= 99.5%` |
| **OPT-02**（长连接 IPC + 并发） | 单键 `Input+Show` P50/P95；8 并发失败率 | `1.25～1.47 ms` / `1.77～2.12 ms`；失败 `97.0%` | 单键 IPC 总 P50 `< 0.45 ms`、P95 `< 0.80 ms`；8～12 并发失败率 **`0%`**，聚合吞吐 `>= 2,500 rps` |
| **OPT-03**（`learning=true` + 模糊音） | `learning_on_typing` P99；`fuzzy_all_m7_long` P95 | `9.98 ms`；`4.21 ms` | `learning_on_typing` P99 `< 3.5 ms`；模糊音无相关字母时 0 额外开销，长句 P95 `< 2.2 ms` |
| **OPT-04**（Broker 0 Hz 空闲） | 60s 纯空闲期 Broker 唤醒次数与 CPU 时间 | 60 次（1 Hz） | 纯空闲 60s 唤醒 **`0 次`**，CPU 增量 `0 ms` |
| **OPT-05**（高刷自适应合并） | 144 Hz / 165 Hz 覆盖率与 `broker_to_render` P95 | `90.8%` (`10.72 ms`) / `74.9%` (`10.33 ms`) | 144 Hz 覆盖率 `>= 98%`，`b2r95 <= 6.5 ms` |
| **OPT-06**（混输/错拼剪枝） | `pure_english_dev` P95；`typo_invalid` Max；`len=8` 尖峰 | `1.46 ms`；`10.04 ms`；`2.58 ms` | 英文/混输 P95 `< 0.70 ms`；错拼 Max `< 3.0 ms`；0 候选退化 |
| **OPT-07**（Emoji 索引/搜索） | 冷开 `:` 耗时；搜索 P95 | `25.73 ms`；`1.61 ms` | 冷开 `< 5.0 ms`；搜索 P95 `< 0.25 ms` |
| **OPT-08**（`WordIndex` 减克隆） | 100,000 条导入词 `WordIndex::load` 耗时 | `337.75 ms` | `< 180 ms` 且无功能差异 |
| **OPT-09**（原生 D2D 候选窗） | 常驻 Private Bytes / 线程数 / 冷启动首帧渲染 | `75 MiB` / `37` 线程 / `~991 ms` | Private `< 25 MiB`；线程 `<= 10`；冷启动首帧 `< 400 ms`；60/120 Hz 覆盖率 `>= 99.9%` |

---

## 二、发版前标准化性能回归命令（可直接复现）

以下命令均使用隔离目录，**不会影响本机已安装的轻羽输入法服务、系统注册表或用户个人词库**：

```powershell
# 1. 构建当前代码 Release 产物
cargo build --release --locked --bin suyan-server --bin verify --bin probe --bin candidate-bench

# 2. 既有官方回归脚本（单测 + 120 句质量与延迟校验）
.\scripts\test-candidates.ps1

# 3. 候选框 30/60/120/240/不限速 3 轮短测（需确认本机无其他 suyan-server 占用管道）
.\scripts\stress-candidate.ps1 -Seconds 5 -Rounds 3 -Rates '30,60,120,144,240,0'

# 4. 完整 15 分钟稳定性长测 + 10 万次 IPC 压测
.\scripts\stress-candidate.ps1 -Soak -Stress

# 5. 本次新增的独立综合压测套件（位于 .cache/performance-audit/bench-tool/，不污染生产代码）
$raw = "$PWD\.cache\performance-audit\raw"
$stage = "$PWD\.cache\performance-audit\stage"
$env:SUYAN_DATA = "$PWD\build\data"
$env:SUYAN_HOME = "$raw\repro_home"
# 5a. 5 轮引擎历史基线 + 22 类场景（含默认 learning=true、模糊音、中英混输、Emoji）
& "$stage\suyan-perf-bench.exe" engine-historical repro 5 "$raw\repro-historical.json"
& "$stage\suyan-perf-bench.exe" engine-scenarios "$raw\repro-scenarios.json"
& "$stage\suyan-perf-bench.exe" engine-wordindex "$raw\repro-wordindex.json"
```

---

## 三、本次未覆盖项与需要补充的实机测试环境

出于沙箱无物理交互桌面、禁止修改系统注册表/默认输入法以及单次会话时长限制，以下测试**未在本轮执行**，需在优化落地后于真实 Windows 桌面环境补充验收：

1. **真实宿主应用端到端测试（L5）**：
   - 待测应用：Windows 11 记事本、VS Code、Google Chrome、Microsoft Edge、微信桌面版、Windows Terminal、JetBrains IDE；
   - 待测项：TSF `private()` COM 耗时、首次激活与窗口切换焦点恢复、光标跟随锚点稳定性、高频快打丢字/重复/异常上屏、中英文状态记忆；
   - 测试方式：在空白临时草稿窗口/本地测试页中人工 + 本地 `host.exe --acceptance` 复测（严禁向真实联系人发送消息或提交表单）。
2. **物理显示器像素级延迟与多屏跨 DPI（L4）**：
   - 使用 120/144/240 Hz 物理显示器 + 主副屏异构 DPI（如 100% + 150%/200%）实测跨屏拖拽候选窗定位、缩放清晰度、`GetPixel` 像素可见延迟及 PresentMon/ETW GPU Present 跟踪。
3. **30 分钟混合场景 & 60 分钟超长稳定性测试**：
   - 本次完成了 **15 分钟持续 120 Hz 高频长测 + 前后各 60 秒空闲恢复**（见 `03-benchmark-results.md`）；30 分钟混合场景与 60 分钟超长稳定性测试因会话时长限制未执行，建议在第二阶段优化合并后于夜间无人值守跑完。
4. **ETW / WPR 内核级缺页与线程唤醒剖析**：
   - 本机已装 `wpr.exe` 但无 `wpa.exe` 且沙箱受限；建议在宿主机以管理员权限运行 `wpr -start GeneralProfile -start CPU -start DiskIO` 采集 30 秒真实打字（`learning=true`）与 60 秒空闲，用 WPA 最终验证 LevelDB 页缓存缺页次数与 Broker 唤醒栈。
