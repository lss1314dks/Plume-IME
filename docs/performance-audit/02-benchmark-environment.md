# 02 · 测试环境、语料规模与现有方法论审查

## 1. 硬件、系统与构建环境基线

| 项目 | 实测配置与版本 |
| :--- | :--- |
| **CPU** | 11th Gen Intel(R) Core(TM) i5-11400H @ 2.70 GHz（6 物理核 / 12 逻辑线程） |
| **物理内存** | 总计 `15.84 GiB`；测试启动前可用物理内存 `1.52 GiB`（**存在系统内存压力，后文分析偶发缺页/调度毛刺时重点说明**） |
| **操作系统** | Windows 10/11 Pro 26H2（Build `26300.10251`） |
| **显示器刷新率与 DPI** | 历史报告本机主屏为 `120 Hz`；本次在进程/桌面隔离沙箱下执行（`EnumDisplaySettings` 返回 `0x0 / 0 Hz`，系统 DPI `96` / 100%），Direct3D11/GPUI 弹窗可正常创建与进入 `Popup::render`，但**无法读取物理桌面像素或实际显示器扫描输出** |
| **Rust / Cargo** | `rustc 1.100.1 (20ddd0171 2026-11-25)` / `cargo 1.100.1 (3acc79c0c 2026-11-05)` |
| **Python / 绘图库** | `Python 3.12.7`（`matplotlib`、`numpy`、`PIL` 可用） |
| **性能分析工具** | `wpr.exe`（Windows Performance Recorder）已安装；`wpa.exe` / `xperf.exe` / `PresentMon.exe` 未安装 |
| **项目版本与 Git 状态** | Workspace `0.1.10`（注：本地工作区正在将 `suyan-settings` 拆至 `crates/settings`），`HEAD = 4ea97966b85497703e6e0350eb03dbff296b6aa3`（脏工作区仅涉及 `settings` 拆分与 `Cargo.lock`，`crates/core`、`crates/engine`、`apps/src/broker.rs`、`apps/src/bin/suyan-server.rs`、`platforms/tsf` 均无未提交改动） |
| **构建模式与编译参数** | `[profile.release]`：`opt-level = 2`，`codegen-units = 16`，`strip = "debuginfo"`；测试均使用基于 `HEAD` 最新编译的 `target/release/*` 与独立压测工具（相同 release 配置），**未复用时间戳较旧的 `build/*.exe`** |
| **Rime 引擎动态库** | 补丁版 `build/rime.dll`（`3,211,264` B，SHA-256 `EEB1E281...`，含 Patch A+B）；同机对照官方原版 `.cache/rime/dist/lib/rime.dll`（`4,098,560` B，SHA-256 `61F5793A...`） |
| **服务冲突与隔离策略** | 沙箱与宿主进程/命名管道天然隔离；本次全程使用独立 `SUYAN_HOME`（`.cache/performance-audit/raw/*`）与隔离部署目录 `.cache/performance-audit/stage/`，**零修改用户配置、个人词库、系统注册表与宿主正在运行的输入法服务** |

## 2. 词库与编译产物规模

| 组件 / 数据文件 | 规模 / 条目数 | 磁盘大小 | 说明 |
| :--- | ---: | ---: | :--- |
| `rime_ice.table.bin`（中文主词库） | `1,874,074` 条（`8105` `8,757` + `base` `543,424` + `ext` `339,221` + `tencent` `981,543` + `others` `905` + `dev` `41` + `extra` `137` + 内联 `46`） | **`60.67 MB`**（`60,668,880` B） | 由 `librime` `mmap` 加载；其中 `tencent` 占 52.4% 词条 |
| `suyan.prism.bin` + 7 份模糊音 prism | 8 套棱镜拼写表 | `24～31 KB` / 份 | 按 `fuzzy_mask (0..7)` 复用同一 `rime_ice.table.bin` |
| `melt_eng.prism.bin` + `table.bin` | `24,256` 条（`en` `21,357` + `en_ext` `2,630` + `dev_tools` `85` + `dev_mixed` `184`） | `1.14 MB` + `653 KB` | 挂载为 `table_translator@english` |
| `resources/technical.tsv` | `24` 条 | `< 1 KB` | 编译期 `include_str!` 进 `WordIndex` |
| `suyan-server.exe`（Release） | — | `14.14 MB` | 含 GPUI + D3D11 + Broker + Engine |
| `suyan_tsf.dll` / `suyan_tsf32.dll` | — | `543 KB` / `471 KB` | x64 / x86 TSF 进程内代理 |

## 3. 现有性能测试工具与方法论审查

在复用既有脚本前，我们对仓内全部基准测试代码做了方法论审计，发现 **6 处显著盲区与统计口径风险**：

| 现有资源 | 覆盖范围 | 审查发现的缺陷与盲区 | 本次审计的补齐策略 |
| :--- | :--- | :--- | :--- |
| `crates/engine/src/bin/verify.rs` | Rime 引擎单线程逐键延迟 + 候选排名 | 1. **硬编码 `learning = false, fuzzy = false`**（第 8～9 行），完全未测默认开启的 LevelDB `userdb`（`learning=true`）与模糊音双会话 `exact_rank`；<br>2. 仅跑 1 轮且未预热，`first_key_us` 混入整体统计；<br>3. 仅输出 P50/P95/P99/Max，缺少 Min/Avg/P90/P99.9/StdDev；<br>4. 仅测 `Key::Char`，未测 `Space`/`Pick`/`Back`/`Next`/`Prev` | 新增 `suyan-perf-bench` 独立工具（置于 `.cache/performance-audit/bench-tool/`），支持 5 轮预热对照、22 类场景（含 `learning=true`、`fuzzy` 全掩码、错拼、退格重打、Emoji、WordIndex 缩放）及完整分位数与 Top-20 慢键落盘 |
| `crates/core/src/bin/candidate-bench.rs` | 候选框刷新率压测客户端 | 1. **闭环同步发压（Coordinated Omission）**：每帧同步阻塞等待 `Input` + `Show` 后再算下一周期 `deadline`，高负载下自动降频，导致系统已卡顿时客户端延迟仍偏低；<br>2. **固定锚点与极简 4 态循环**：锚点 `Anchor(310,300,324)` 永不变化，只敲 `ni/nih/niha/nihao` + `Back`，未覆盖真实打字的光标右移、长句折行、同页高亮、显隐切换与 Emoji 面板 | 1. 保留固定锚点全刷新率矩阵（`30/60/90/120/144/165/240/不限速`）复现历史口径；<br>2. 增补 `moving`（光标跟随）、`highlight`（同页高亮）、`long_wrap`（长句折行）、`show_hide`、`emoji` 五形态测试；<br>3. 新增 1～12 并发客户端压力测试暴露排队与管道争用崩溃点 |
| `scripts/candidate-stats.py` & `apps/src/perf.rs` | 服务端阶段计时与聚合 | 1. `fps` 统计的是进入 `Popup::render` 的不同更新数，**不等同于 DWM 合成或屏幕扫描帧率**；<br>2. `ipc95` 仅统计 `Action::Input`，**遗漏了紧随其后的第二次同步 `Action::Show` IPC 往返**；<br>3. `SUYAN_PERF=1` 写 stderr 经 `Mutex<BufWriter>`，且仅统计 `input->render` 首帧 | 解析脚本同时统计 `input_ipc` + `show_ipc` 双往返、帧间隔 `>16.67ms / >33.33ms / >50ms`、以及 `engine / queue / layout / place / wait / broker_to_render` 全分位数；在报告中明确标注“进程内渲染边界”与“物理显示边界” |
| `scripts/stress.ps1` & `crates/core/src/bin/probe.rs` | 10 万次单线程 IPC 压测 | 全程不发 `Action::Show`，完全未驱动 GPUI 渲染；且 `stress.ps1` 开启了 `SUYAN_DIAG=1`；同时单线程无法暴露 4 个 Pipe Worker 线程的并发瓶颈 | 独立复测 `probe --stress` 100,008 次作为历史对照，同时新增 `ipc-micro`（拆解 `serde_json` / `Ping` / `Nav` / `Show` / `Focus` 池命中与冷建）及阶梯速率与多并发压测 |
| `platforms/tsf/src/bin/host.rs` | 本地 RichEdit TSF 集成功能验收 | 依赖系统已注册的 TSF COM CLSID 且需要前台交互桌面焦点，且每键硬编码 `pump(20)`，用于功能验收而非微秒级延迟基准 | 不修改系统注册表与默认输入法；明确将 TSF 宿主与真实桌面应用（VS Code / Chrome / 微信 / 记事本 / Windows Terminal）划归端到端测试边界与后续实机补充清单 |
| 环境干扰因素 | 系统物理内存余量与后台调度 | 测试时宿主机 `AvailPhysGB ≈ 1.52 GiB`，OS 后台页面回收与线程调度会引入偶发单键尖峰（数 ms 至数十 ms） | 关键测试统一执行 3～5 轮，完整披露每轮波动与异常 Max 样本，**不删除任何异常值**，并在瓶颈分析中区分“算法/代码固有开销”与“OS 缺页/调度抖动” |

## 4. 本次测试分层与边界定义

为避免将局部指标误读为端到端体验，所有测试结果严格按以下 5 层归类：
1. **L1 · 输入引擎内测（进程内）**：`Session::input()` / `Engine::open()` / `WordIndex::load()` / `EmojiSession`，零 IPC、零渲染。
2. **L2 · IPC 与 Broker 集成测（跨进程无渲染 / 含入队）**：`ipc-micro`、`ipc-step`、`ipc-concurrent`、`probe --stress`。
3. **L3 · 候选框渲染链路测（跨进程至 `Popup::render`）**：`render-matrix`（E1/E2）与 15 分钟持续稳定性长测（Run F），测量 `Input` → `Engine` → `Show` → `UI` → `Layout` → `SetWindowPos (place)` → `Popup::render`。
4. **L4 · 桌面像素级可见边界（历史实测参考）**：引用历史报告 `GetPixel` 高亮实测（P50 `9.88 ms`, P95 `12.58 ms`），明确标注本次沙箱环境无法直接抓取物理屏幕像素。
5. **L5 · TSF + 真实宿主端到端边界（未实机执行）**：受沙箱无交互桌面与禁止改动系统注册表约束，未在记事本/VS Code/Chrome/微信/Terminal 中执行物理键盘端到端采样，已在报告中单独列出边界与复测方法。
