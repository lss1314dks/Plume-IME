# 阶段 1～2 优化实施与实测验收报告（OPT-01 ～ OPT-08）

> **验收日期**：2026-12-16 · **实施范围**：阶段 1（`OPT-01` / `OPT-04` / `OPT-05` / `OPT-07` / `OPT-08`）+ 阶段 2（`OPT-02` / `OPT-03` Part A & B / `OPT-06`）；阶段 3（`OPT-09` 原生 Win32 + Direct2D 候选窗重写）暂未实施。  
> **构建与隔离说明**：全部 Release（`opt-level=2`）实测均在 `.cache/performance-audit/` 下使用独立 `SUYAN_HOME` 完成；渲染复测因用户主机正在运行 `C:\Program Files\SuyanIME\suyan-server.exe`，采用仅重命名测试管道/互斥锁的 `.cache/performance-audit/stage_iso/` 隔离副本执行，**未关闭用户服务、未修改系统默认输入法或注册表、未写入用户个人词库**。

---

## 一、实施清单与源码变更范围

| 优化项 | 实施内容 | 变更文件 |
| :--- | :--- | :--- |
| **OPT-01** | 拆分窗口几何缓存（`PlacedRect`），owner 未变时跳过 `SetWindowLongPtrW(GWLP_HWNDPARENT)`，尺寸未变时传 `SWP_NOSIZE`、位置未变时传 `SWP_NOMOVE`/`SWP_NOZORDER`；将 `visual_changed` 中 `v.a != a` 收窄为 `v.a.sink != a.sink`，纯锚点移动且无尺寸/文本变化时不触发 GPUI 重绘 | `apps/src/native.rs`、`apps/src/bin/suyan-server.rs` |
| **OPT-02** | 客户端 `thread_local!` 长连接复用 Named Pipe 句柄、`OVERLAPPED` 事件与 32 KiB 应答缓冲（断线自动重连一次、`ERROR_PIPE_BUSY` 指数/短退避重试、`Action::Shutdown` 主动断开）；服务端改为 `PIPE_UNLIMITED_INSTANCES` + 4 监听线程 + 每连接持久读写循环（上限 64 连接）、单连接仅鉴权一次、移除常规消息的 `FlushFileBuffers`；`Broker` 通道容量 `16 → 64`；TSF 端 `text_same` 且已有上次锚点时跳过冗余 `GetTextExt` COM 查询 | `crates/core/src/ipc.rs`、`apps/src/broker.rs`、`platforms/tsf/src/edit.rs` |
| **OPT-03** | **Part A**：`Session::may_trigger_fuzzy(mask, raw)` 按模糊音掩码位做字节快筛（无对应声韵母时跳过 `exact` 独立会话查询）。<br>**Part B**：新增 `librime` 补丁 `0003-user-dict-cache-fast-lookup.patch`，消除默认 `learning=true` 下 `UserDictionary::Lookup()` 在音节图每顶点调用 LevelDB `FetchTickCount()`、空/小 `pending_` 下的无谓 `hash_set` 分配与双扫描、`pending_` 重建阈值从 `1000 → 32` 并在提交事务后同步重建、`TranslateCodeToString` 去二次查找与拷贝 | `crates/engine/src/lib.rs`、`patches/librime-1.18.0/0003-user-dict-cache-fast-lookup.patch`、`scripts/build-librime.ps1` |
| **OPT-04** | 新增 `emoji_history_dirty()` 与 `next_idle_wait(...)`，Broker 在无脏写且无超时会话时进入无限阻塞 `rx.recv()`（0 Hz 空闲唤醒），替代原有的 1 秒周期轮询 | `crates/engine/src/emoji.rs`、`crates/engine/src/lib.rs`、`apps/src/broker.rs` |
| **OPT-05** | 通过 `MONITORINFOEXW` + `EnumDisplaySettingsW` 读取当前显示器刷新率 `WorkArea.hz`，按 `(750_000 / hz).clamp(2_800, 6_500) µs` 动态调整合并窗口（无头回退 `4.5 ms`）；使用缓存的高精度等待定时器 `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION` 替代粗粒度 `sleep` | `apps/src/native.rs`、`apps/src/bin/suyan-server.rs` |
| **OPT-06** | 优化 `0002-syllabifier-per-vertex-dominance.patch`：将 `per_vertex` 启用条件从 `farthest > 8` 细化为 `farthest > 8 \|\| (farthest >= 6 && vertices[farthest - 1] <= kFuzzySpelling)`，同时在已有 `<= kFuzzySpelling` 的跨度上剪除被支配的 `kAbbreviation` 音节，平滑 6～8 键裸尾峰与错误拼音/无匹配退化 | `patches/librime-1.18.0/0002-syllabifier-per-vertex-dominance.patch` |
| **OPT-07** | Emoji 目录改为扁平池化结构（`shortcode_pool` / `alias_pool` + 索引切片）与 ASCII 大小写无关匹配，消除逐条 `Vec` / `name_lower: String` 堆分配；移除冗余 `seen: HashSet`；`History::slice()` 零拷贝借用；`push_query` 增量收窄子集搜索 `refresh_with_subset` | `crates/engine/src/emoji.rs` |
| **OPT-08** | `WordIndex::build` 预估容量并移除重复的 `HashSet<(String, String)>`，改为在 `words` 内按 `(code, text)` 原地去重 | `crates/engine/src/lib.rs` |

> **补丁版 `rime.dll` 构建产物**：基于新补丁集（`0001` + `0002` + `0003`）已独立编出 `.cache/performance-audit/librime-build/bin/rime.dll`（SHA-256：`B2C8C974699BF8DC507987BE00DDA994B25C4BB4E237B9CC01633A91E6EF5CD2`），后续使用 `scripts/build-librime.ps1` 构建将自动合入全部三份补丁。

---

## 二、核心指标优化前后实测对比

### 2.1 输入引擎（L1，隔离 Release，含新补丁版 `rime.dll`）

| 场景 / 指标 | 优化前（基线） | 优化后（实测） | 变化幅度 | 对应优化项 |
| :--- | ---: | ---: | :---: | :---: |
| **`learning_on_typing`（默认真实学习）P50** | `545.6 µs` | **`149.2 µs`** | **3.66× 提速（-72.7%）** | OPT-03B |
| **`learning_on_typing` P95** | `2,516.6 µs` | **`362.5 µs`** | **6.94× 提速（-85.6%）** | OPT-03B |
| **`learning_on_typing` P99** | `9,983.2 µs` | **`545.7 µs`** | **18.3× 提速（-94.5%）** | OPT-03B |
| **`learning_on_typing` Max** | `34,220.4 µs` | **`865.9 µs`** | **39.5× 提速（-97.5%）** | OPT-03B |
| **`learning_on_commit` P95 / P99 / Max** | `241.1 / 950.3 / 1,707 µs` | **`77.7 / 93.7 / 107.7 µs`** | **P99 10.1× / Max 15.9×** | OPT-03B |
| **Emoji 首次打开冷耗时** | `25.73 ms` | **`1.91 ms`** | **13.5× 提速（-92.6%）** | OPT-07 |
| **Emoji 检索 P50 / P95 / P99 / Max** | `571 / 1,611 / 3,723 / 26,401 µs` | **`25.3 / 310.8 / 367.8 / 474.7 µs`** | **P50 22.6× / Max 55.6×** | OPT-07 |
| **`WordIndex::load`（100,000 词条）** | `337.75 ms` | **`69.60 ms`** | **4.85× 提速（-79.4%）** | OPT-08 |
| **`WordIndex::load`（50,000 词条）** | `147.17 ms` | **`37.37 ms`** | **3.94× 提速（-74.6%）** | OPT-08 |
| **全开模糊音长句 `fuzzy_all_m7_long` P95 / Max** | `4,213 / 7,088 µs` | **`2,276 / 3,501 µs`** | **-46.0% / -50.6%** | OPT-03A + OPT-06 |
| **错误拼音 `typo_invalid` P95 / Max** | `3,980 / 10,044 µs` | **`2,368 / 4,149 µs`** | **-40.5% / -58.7%** | OPT-06 |
| **无匹配 `zero_match` P95 / Max** | `3,282 / 13,294 µs` | **`1,340 / 2,508 µs`** | **-59.2% / -81.1%** | OPT-06 |
| **连删重输 `backspace_and_retype` P95 / Max** | `5,603 / 15,132 µs` | **`3,912 / 5,532 µs`** | **-30.2% / -63.4%** | OPT-06 |
| **纯英文开发词 `pure_english_dev` P95 / Max** | `1,462 / 3,632 µs` | **`1,022 / 2,487 µs`** | **-30.1% / -31.5%** | OPT-06 |
| **120 句历史回归（5 轮合并）P95 / P99 / Max** | `657.5 / 1,011.7 / 6,631.5 µs` | **`588.9 / 863.7 / 3,276.1 µs`** | **P95 -10.4% / Max -50.6%** | OPT-03B + OPT-06 |

### 2.2 IPC 进程间通信与并发（L2）

| 测试项 | 优化前（基线） | 优化后（实测） | 变化幅度 |
| :--- | ---: | ---: | :---: |
| **`ipc_ping_noop` P50 / 吞吐** | `353.0 µs` / `2,779 rps` | **`43.4 µs` / `20,615 rps`** | **8.1× 低延迟 / 7.4× 吞吐** |
| **`ipc_input_short_char` P50 / P95** | `561.7 / 829.2 µs` | **`107.9 / 173.0 µs`** | **5.2× / 4.8×** |
| **`ipc_show_fixed_anchor` P50 / P95** | `387.2 / 604.9 µs` | **`41.6 / 71.5 µs`** | **9.3× / 8.5×** |
| **`ipc_show_moving_anchor` P50 / P95** | `518.5 / 738.8 µs` | **`58.7 / 87.6 µs`** | **8.8× / 8.4×** |
| **阶梯 `input+show` 60 Hz 单键总耗时 P50 / P95** | `1,473.9 / 2,117.7 µs` | **`379.6 / 580.9 µs`** | **3.88× / 3.65×** |
| **阶梯 `input+show` 1000 Hz 实际吞吐 / 总耗时 P95** | `816.8/s`（饱和）/ `1,702.2 µs` | **`1,000.0/s`（无饱和）/ `364.6 µs`** | **达标 / 4.67×** |
| **阶梯 `input+show` 无限制极限吞吐** | `815.1 键/秒` | **`4,938.5 键/秒`** | **6.06×** |
| **`probe --stress`（100,008 次）P50 / P95 / P99 / Max** | `472 / 826 / 1,032 / 7,464 µs` | **`119 / 281 / 375 / 3,558 µs`** | **P50 3.97× / P99 2.75×** |
| **多客户端并发 4 workers（总吞吐 / 失败数 / P99）** | `1,430 rps` / `23` 失败 / `5,992 µs` | **`15,477 rps` / `0` 失败 / `590.8 µs`** | **10.8× / 0 失败 / 10.1×** |
| **多客户端并发 8 workers（总吞吐 / 失败数 / P99）** | `335.8 rps` / `42,944` 失败（97%）/ `21,998 µs` | **`17,945 rps` / `0` 失败 / `883.7 µs`** | **53.4× / 0 失败 / 24.9×** |
| **多客户端并发 12 workers（总吞吐 / 失败数 / P99）** | `326.9 rps` / `70,941` 失败（98%）/ `25,867 µs` | **`16,871 rps` / `0` 失败 / `1,417 µs`** | **51.6× / 0 失败 / 18.3×** |

### 2.3 候选框渲染与高刷调度（L3，隔离副本 `stage_iso`，3 轮中位数）

| 场景与目标频率 | 指标 | 优化前（基线） | 优化后（实测） | 变化幅度 |
| :--- | :--- | ---: | ---: | :---: |
| **`fixed` 144 Hz** | FPS / 覆盖率 | `130.80` / `90.83%` | **`144.00` / `100.00%`** | **满帧锁定（+9.17 pt）** |
| **`fixed` 144 Hz** | `gap95` / `place95` / `b2r95` | `9.34 / 3.93 / 10.72 ms` | **`7.75 / 3.05 / 3.82 ms`** | **`b2r95` -64.3%** |
| **`fixed` 165 Hz** | FPS / 覆盖率 / `gap95` | `123.60` / `74.91%` / `14.80 ms` | **`145.80` / `88.36%` / `8.25 ms`** | **FPS +18.0% / `gap95` -44.3%** |
| **`fixed` 240 Hz** | FPS / `>16.7 ms` 帧数（3 轮合计） | `101.60` / `37 帧` | **`117.20` / `8 帧`** | **FPS +15.4% / 卡顿帧 -78%** |
| **`moving` 60 Hz** | `place95` / `b2r95` / `gap95` | `6.22 / 9.56 / 19.53 ms` | **`3.37 / 4.09 / 17.42 ms`** | **`place95` -45.9% / `b2r95` -57.3%** |
| **`moving` 120 Hz** | `place95` / `b2r95` / `>16.7 ms` 帧数 | `5.91 / 11.29 ms` / `49 帧` | **`4.77 / 5.47 ms` / `14 帧`** | **`b2r95` -51.5% / 卡顿帧 -71%** |
| **`moving` 240 Hz** | FPS / `gap95` / `place95` / `>16.7 ms` | `123.6 / 13.09 / 5.35 ms` / `25` | **`150.6 / 8.94 / 3.22 ms` / `11`** | **FPS +21.8% / `place95` -39.8%** |
| **`moving` 资源** | 均核 CPU（50s 压测） | `0.511 核` | **`0.430 核`** | **-15.8%** |
| **`highlight` 120 Hz** | FPS / 覆盖率 / `>16.7 ms` / `b2r95` | `108.2` / `90.17%` / `29 帧` / `8.15 ms` | **`120.0` / `100.00%` / `1 帧` / `6.54 ms`** | **满帧 / 卡顿帧 -96.6%** |
| **`highlight` 资源** | 均核 CPU / 峰值 CPU | `0.133` / `0.398 核` | **`0.116` / `0.298 核`** | **-13.2% / -25.1%** |
| **`emoji` 60 Hz** | `gap95` / `b2r95` | `21.79 / 7.75 ms` | **`19.71 / 6.37 ms`** | **`b2r95` -17.8%** |

> **空闲资源说明（OPT-04 边界验证）**：优化后 `suyan-server` 空闲线程降至 `24`（高压后稳定在 `31～37`），Broker 线程已实现 0 Hz 零唤醒；纯空闲 60s 测得 CPU 仍约 `0.484 s`（`0.008` 核），证实残余空闲 CPU、约 `66～75 MiB` Private Bytes 与 `~634 ms` 冷启动时间均来自 GPUI + D3D11 弹窗框架本身，需由阶段 3（`OPT-09` 原生 Win32 + Direct2D 候选窗）根治。

---

## 三、质量红线与兼容性回归结果

| 门禁检查项 | 预期红线 | 实测结果 | 结论 |
| :--- | :--- | :--- | :---: |
| `cargo test --locked --release --workspace --lib --bins -- --test-threads=1` | 全部通过 | **27/27 通过**（含新版 `rime.dll`） | **PASS** |
| `cargo check --release --locked -p suyan-tsf --target i686-pc-windows-msvc` | 0 错误 | **0 错误通过** | **PASS** |
| `probe --check-expired-session` | 通过 | **通过** | **PASS** |
| `sentences_120` 准确率（5 轮） | 首选 `>= 100/120` | **首选 `100/120`、可见 `100/120`、上屏 `100/120`** | **PASS（0 退化）** |
| `dev_tools_85` 准确率（5 轮） | 首选 `85/85` | **首选 `85/85`、可见 `85/85`、上屏 `85/85`** | **PASS（0 退化）** |
| `dev_mixed_184` 准确率（5 轮） | 首选 `>= 178/184`、可见/上屏 `184/184` | **首选 `179/184`（+1 改善）、可见 `184/184`、上屏 `184/184`** | **PASS（优于基线）** |
| 模糊音掩码 `0..7` 回归（12 经典词 + `bashengc`） | 经典词零差异 | 12 经典词 **0 差异**；`bashengc` 一致改善为 `把生产` | **PASS** |
| 渲染压测资源稳定性（句柄 / GDI / USER） | 无增长泄漏 | GDI 恒 `39～40`、USER 恒 `11～13`、句柄平稳回落 | **PASS** |
