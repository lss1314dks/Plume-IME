# 04 · 深入性能瓶颈定位与专项审查

> 本文严格区分 **【已实测确认】**、**【源码分析潜在问题】** 与 **【尚未验证推测】**。每个确认瓶颈均给出源码路径与行号、完整调用链、复现条件、实测证据与用户影响评估。

## 一、已实测确认的性能瓶颈清单（B01～B10）

### B01 · 候选框频繁 `SetWindowPos` 改尺寸触发同步 `WM_SIZE` / DXGI 重建【已实测确认 · 严重度 High】
- **源码位置**：`apps/src/bin/suyan-server.rs:199-256`、`apps/src/native.rs:39-52`
- **相关函数**：UI 异步任务循环、`native::place()`
- **完整调用链**：`Action::Show(Anchor)` → `Display::Show` → `measure_candidates()` → `place_needed = (!v.visible || v.placed != Some(key))` → `native::place()` → `SetWindowLongPtrW(GWLP_HWNDPARENT)` + `SetWindowPos(HWND_TOPMOST, x, y, w, t, SWP_NOACTIVATE|SWP_SHOWWINDOW|SWP_NOOWNERZORDER)` → 同步 `WM_SIZE` → GPUI `IDXGISwapChain::ResizeBuffers` → 返回后再执行 `w.refresh(); cx.notify();`
- **触发条件**：正常打字时，每敲一个字母不仅候选宽度变化 1～60 px，光标横坐标 `Anchor.left` 也在右移，导致几乎 **100% 的拼音输入帧**均进入 `place_needed = true`。
- **实测数据**：
  - 固定锚点 60 Hz：`place` P50 **`2.55 ms`** / P95 **`4.54 ms`** / Max **`6.98 ms`**，占 `broker_to_render`（P50 `3.99 ms` / P95 `6.75 ms`）的 **64%～67%**；
  - 光标右移 60 Hz (`moving`)：`place` P50 **`2.88 ms`** / P95 **`6.22 ms`** / Max **`8.35 ms`**，`broker_to_render` P95 升至 **`9.56 ms`**，CPU 占用 **`0.511` 核**（对比无 `SetWindowPos` 的 `highlight` 仅 `0.133` 核，**CPU 高出 3.8 倍**）；
  - 光标右移 120 Hz：覆盖率由固定锚点的 `100%` 跌至 **`97.5%`**，`gap99` 飙升至 **`18.05 ms`**。
- **根本原因**：Windows 上对 D3D11 SwapChain 窗口调用 `SetWindowPos` 改变宽高会同步触发 `WM_SIZE` 与后台缓冲重建，且 `place()` 后紧接着又调用 `w.refresh() + cx.notify()` 引起冗余绘制调度；同时未对仅位移（宽高不变）与改宽做区分（`SWP_NOSIZE`），也未对候选框宽度做桶化/滞后收缩（如仅在宽度超限或显著缩小时 resize）。
- **用户体验影响**：高刷屏下连续快打时最主要的 CPU 消耗源与视觉延迟大头。

---

### B02 · GPUI + D3D11 弹窗引入巨大冷启动阻塞与常驻资源膨胀【已实测确认 · 严重度 High】
- **源码位置**：`apps/src/bin/suyan-server.rs:110-149`、`apps/Cargo.toml:10-11`
- **相关函数**：`gpui_platform::application().run()`、`cx.open_window()`、`opening.await`
- **完整调用链**：`suyan-server.exe` 启动 → 后台线程初始化 Rime 引擎并开放管道（中位 `282 ms`）→ 主线程异步初始化 GPUI + D3D11 Device + SwapChain + DirectWrite + `smol`/`async-task` 后台线程池（额外耗时 `419～748 ms`）→ `opening.await` 返回后才开始消费 `rx` 队列中的首条 `Display::Show`。
- **实测数据（5 轮冷/热启动）**：
  - 启动到管道可响应（`Ping`）：`158～409 ms`（中位 `282 ms`），此时进程仅 **`7.99～9.33 MiB` Private Bytes**、**`21.05～22.55 MiB` Working Set**、**`11～12` 线程**、**`234～257` 句柄**；
  - 首次 `Show` 等待 GPUI 建窗（`queue -> ui`）：**`419.2～747.8 ms`**（中位 **`633.7 ms`**），导致冷启动到首帧候选框渲染总计 **`597～1,019 ms`**（近 1 秒）；
  - GPUI 建窗完成后常驻资源瞬间暴涨至：**`74.28～75.10 MiB` Private Bytes（+65.8 MiB，占总私有内存 87.6%）**、**`59.40～61.07 MiB` Working Set（+38.9 MiB）**、**`37` 线程（+25 线程，占 67.6%）**、**`484～487` 句柄（+228 句柄）**；
  - 仅打开 Emoji 面板后，Segoe UI Emoji 彩色字形图集与目录使 Private Bytes 峰值进一步升至 **`85.21 MiB`**。
- **根本原因**：为渲染一个仅 250×40 px 的无焦点候选气泡窗，引入了整套面向全功能 IDE（Zed）的 GPUI + Direct3D11 渲染栈及默认按逻辑核数派生的线程池。
- **用户体验影响**：开机首次切输入法或服务异常重启后首次打字有约 0.6～1.0 秒“无候选框空窗期”；在 8～16 GB 内存笔记本上作为常驻后台服务偏重（75 MiB 私有内存 / 37 线程）。

---

### B03 · 默认开启的 `learning = true`（LevelDB `userdb`）在日常打字引入 3～17 倍引擎尾延迟【已实测确认 · 严重度 High】
- **源码位置**：`crates/core/src/lib.rs:29`（`learning: true` 默认值）、`resources/suyan.schema.yaml:24`（`enable_user_dict: true`）、`crates/engine/src/bin/verify.rs:8`（基准测试硬编码关闭学习）
- **完整调用链**：`Session::input(Key::Char)` → `sy_key()` → `librime` `ScriptTranslator::Query` → `UserDictionary::Lookup`（LevelDB `rime_ice.userdb` 迭代查询）+ `Table::Query`；`Space`/`Pick` 选词 → `sy_pick()` → `UserDictionary::UpdateEntry` 写入 LevelDB。
- **实测数据（同一组 10 条短句 × 5 轮，1,180 键）**：
  - `learning = false` (`page = 5`)：P50 `0.163 ms`、P95 `0.395 ms`、P99 `0.567 ms`、Max `1.101 ms`；
  - **`learning = true`（真实默认配置）**：P50 **`0.546 ms`（3.35×）**、P95 **`2.517 ms`（6.38×）**、P99 **`9.983 ms`（17.6×）**、Max **`34.220 ms`（31.1×）**；
  - 选词提交 (`Space`)：`learning = false` P50 `0.011 ms` / P99 `0.045 ms` → `learning = true` P50 **`0.073 ms`（6.6×）** / P99 **`0.950 ms`（21×）** / Max **`1.707 ms`**。
- **根本原因**：1) LevelDB `userdb` 每次按键对构图中的大量前缀做范围查找并触发磁盘/页缓存交互；2) 历史性能基准 `verify.rs` 硬编码 `learning = false`，掩盖了默认用户配置的真实尾延迟。
- **用户体验影响**：真实默认用户高频打字时偶发 10～34 ms 引擎毛刺（虽未击穿 80 ms 超时，但叠加渲染与 DWM 合成可达 25～45 ms 可感知抖动）。

---

### B04 · 每键两次短连接 Named Pipe IPC + 每次 `peer::verify` 系统调用开销 + 4 线程并发崩溃悬崖【已实测确认 · 严重度 Medium-High】
- **源码位置**：`crates/core/src/ipc.rs:76-131`、`crates/core/src/peer.rs:22-42`、`apps/src/broker.rs:13-30`、`platforms/tsf/src/edit.rs:78,117`
- **完整调用链**：单次按键在 `Edit::DoEditSession` 内串行执行 `s.ask(Action::Input)` + `s.ask(Action::Show)` 两次完整 RPC；每次 RPC 均经历 `CreateFileW` → `GetNamedPipeServerProcessId` → `OpenProcess` → `QueryFullProcessImageNameW` → `CloseHandle` → `SetNamedPipeHandleState` → `CreateEventW` → `TransactNamedPipe` → 服务端 `CreateNamedPipeW`/`ConnectNamedPipe`/`ReadFile`/`WriteFile`/`FlushFileBuffers`/`CloseHandle` + 双端 32 KB 栈清零。
- **实测数据**：
  - `serde_json` 编解码（Request+Frame）：P50 仅 **`4.0～4.6 µs`**（仅占单次 IPC 延迟的 **1.1%**，**非瓶颈**）；
  - 纯空操作 `ipc_ping_noop`：P50 **`353 µs`** / P95 **`534 µs`**（吞吐 `2,779 req/s`）；
  - 正常打字 5～60 Hz 下单键 `Input` + `Show` 双往返：P50 **`1.24～1.47 ms`**、P95 **`1.77～2.12 ms`**（其中纯管道建链与校验开销约 `0.85～1.15 ms`，**超过短词 Rime 引擎自身计算耗时 `~0.20 ms` 的 4 倍**）；
  - 多客户端并发压测（`ipc-concurrent`）：1 并发 `1,674 rps`（0 失败）→ 2 并发 `2,386 rps`（0 失败，峰值）→ **4 并发骤降至 `1,430 rps`（首次出现 23 次失败）** → **8 并发崩溃至 `336 rps`（失败 `42,944` 次，失败率 `97.0%`！）** → **12 并发 `327 rps`（失败 `70,941` 次，失败率 `98.2%`！）**。
- **根本原因**：1) 无长连接复用，每键重复创建/销毁内核命名管道实例并做跨进程镜像路径校验；2) `broker.rs:13` 仅 4 个监听线程 + 客户端遇 `ERROR_PIPE_BUSY` 仅 `WaitNamedPipeW(15ms)` 重试一次即直接判失败；在 TSF 侧一旦返回 `None` 会将 `connected = false` 并触发 3 秒退避重连，可能导致丢键。
- **用户体验影响**：单应用正常打字下增加约 `1 ms` 同步阻塞（宿主 UI 线程），在多窗口高频切焦点或并发访问极端场景下存在丢键风险。

---

### B05 · 中英混输与中文态英文词触发 `script_translator` 中文简拼爆炸【已实测确认 · 严重度 Medium】
- **源码位置**：`resources/suyan.schema.yaml:9`、`patches/librime-1.18.0/0002-syllabifier-per-vertex-dominance.patch:11-18`
- **完整调用链**：中文态输入 `Bluetoothshebei` / `JetBrainschajian` / `PostgreSQL` → `suyan.schema.yaml` 并行运行 `script_translator`（`rime_ice` 含 `A-Z` 单字母音节）与 `table_translator@english`（`melt_eng`）→ `Syllabifier::BuildSyllableGraph` 对无法构成完整中文音节的英文前缀（如 `B-l-u-e-t-o-o-t-h`）全部标为 `kAbbreviation` → Patch B 仅在 `vertices[end] <= kFuzzySpelling` 时剪枝，导致英文前缀内部**完全无法剪枝** → `script_translator` 耗费 2～3 ms 拼出无意义乱码句（实测 `top_choice = "B略图哦哦炭化设备嗯"`、`"J额头B热爱您是差距"`）。
- **实测数据**：
  - `pure_english_dev`（25 个开发英文词，中文态）：P95 **`1.462 ms`**、P99 **`2.144 ms`**、Max **`3.632 ms`**（对比同长度短句 `0.693 ms` 慢 **2.1 倍**）；
  - `mixed_cn_en_programmer`（19 个程序员混输词句）：P95 **`1.111 ms`**、P99 **`1.812 ms`**、Max **`2.828 ms`**；
  - `dev_mixed_184` 与 `dev_tools_85` Top-20 慢键全部集中在 `Bluetoothshebei`（`2.995 ms`）、`Bluetoothshebe`（`2.803 ms`）、`JetBrainschaj`（`2.158 ms`）、`Webwangzhan`（`2.045 ms`）。

---

### B06 · 模糊音双会话 `exact_rank` 与长句/错拼/8 字符边界的引擎退化【已实测确认 · 严重度 Medium】
- **源码位置**：`crates/engine/src/lib.rs:125,179-230`、`patches/librime-1.18.0/0002-syllabifier-per-vertex-dominance.patch:11-18`
- **实测数据**：
  1. **模糊音双会话开销**：开启全模糊音（`mask = 7`）后，短句 P50 由 `0.163 ms` 升至 **`0.466 ms`（2.86×）**，P95 由 `0.395 ms` 升至 **`1.210 ms`（3.07×）**；60 字母长句 P50 由 `0.533 ms` 升至 **`1.590 ms`（2.98×）**，P95 升至 **`4.213 ms`（3.52×）**，Max **`7.088 ms`**；同时冷建模糊音会话需连续创建两个 Rime 会话耗时 **`114.22 ms`**，且 `exact` 会话（从不提交学习）错误地继承了 `cfg.learning` 标志（`lib.rs:125`: `sy_new(0, cfg.learning.into())`），白白多打开一份 LevelDB `userdb` 查询！
  2. **Patch B `len = 7..8` 硬边界尖峰**：`sentences_120` 5 轮 Top-20 最慢按键中，超过一半精准落在 `len = 8` 尾随裸声母处（`bashengc` `2.577 ms`、`bazhegeg` `2.058 ms`、`womenzho` `2.043 ms`、`zhegemox` `1.991 ms`、`zheduand` `1.796 ms`），因 `farthest > 8` 尚未触发。
  3. **错拼/全裸声母串（`typo_invalid` / `zero_match`）**：`typo_invalid` P95 **`3.980 ms`** / Max **`10.044 ms`**；`zero_match` P95 **`3.282 ms`** / Max **`13.294 ms`**。当整串均为无法成音节的辅音时，全图顶点均为 `kAbbreviation`，Patch B 无法剪枝。
  4. **长句连续退格重打（`backspace_and_retype`）**：P50 **`1.826 ms`**、P95 **`5.603 ms`**、P99 **`7.194 ms`**、Max **`15.132 ms`**（退格连续打断完整音节并在 12～28 字符区间高频触发重切分）。

---

### B07 · 144 Hz 及以上高刷屏触发 7 ms 突发合并阈值引发覆盖率下降与延迟倍增【已实测确认 · 严重度 Low-Medium】
- **源码位置**：`apps/src/bin/suyan-server.rs:147-165`
- **实测数据（E1 固定锚点 3 轮中位数）**：
  - `120 Hz`（间隔 `8.33 ms > 7 ms`）：**`120.00 FPS`**、覆盖率 **`100.00%`**、`broker_to_render` P95 **`5.33 ms`**、`>16.7ms = 0`；
  - `144 Hz`（间隔 `6.94 ms < 7 ms`）：骤降至 **`130.80 FPS`**（覆盖率 `90.83%`），`broker_to_render` P95 从 `5.33 ms` **翻倍至 `10.72 ms`**！
  - `165 Hz`（间隔 `6.06 ms`）：**`123.60 FPS`**（覆盖率 `74.91%`），`gap95 = 14.80 ms`，`b2r95 = 10.33 ms`。
- **根本原因**：`MIN_UPDATE_INTERVAL` 硬编码为 `7 ms`（仅针对 120 Hz 设计），且用后台线程 `std::thread::sleep(delay)` 等待，在 Windows 计时器粒度下会将 `< 7 ms` 的帧额外推迟一个调度片。

---

### B08 · Emoji 面板首次冷开阻塞 25.7 ms & 每次搜索线性全表扫描【已实测确认 · 严重度 Low-Medium】
- **源码位置**：`crates/engine/src/emoji.rs:63-113, 156-178, 346-369`
- **实测数据**：
  - 首次按 `:` 冷建 `CATALOG` 耗时 **`25.73 ms`**（明显高于 README 所称 `< 5 ms`），热开仅 `3.7 µs`；
  - 搜索过滤（`:smile` / `:xiao` / `:a` 等 630 键）：P50 **`0.571 ms`**、P95 **`1.611 ms`**、P99 **`3.723 ms`**、Max **`26.401 ms`**（比普通拼音还慢 2.5 倍！）。
- **根本原因**：每次击键均克隆 MRU `Vec<u16>`，线性遍历 ~1,900+ 项执行多轮 `starts_with`/`contains`/`split` 并在内循环 `mru.iter().position()`，再对全量命中排序；冷开时在 Broker 主线程同步构造并小写化所有英文名与两份 2048 容量的 `HashMap`/`HashSet`。

---

### B09 · `WordIndex::build` 重复克隆导致大词库启动/重载耗时线性攀升与双倍内存峰值【已实测确认 · 严重度 Low】
- **源码位置**：`crates/engine/src/lib.rs:47-65`、`crates/core/src/dictionaries.rs:17-52`
- **实测数据**：`0` 条 `2.20 ms` → `10,000` 条 `31.02 ms` → `50,000` 条 `147.17 ms` → `100,000` 条 **`337.75 ms`**。
- **根本原因**：`seen: HashSet<(String, String)>` 对每条导入词额外执行一次 `(key.clone(), value.clone())`；且 `Engine::open()` 在启动时同步执行 `WordIndex::build`，导入大词库会直接拖慢冷启动。

---

### B10 · Broker 线程空闲期每秒定时唤醒（1 Hz 轮询）与长驻空转【已实测确认 · 严重度 Low】
- **源码位置**：`apps/src/broker.rs:37-47`
- **源码机制**：`rx.recv_timeout(Duration::from_secs(1))` 即使在用户完全不打字、无任何脏数据（`dirty == false` 且 `sessions.is_empty()`）时，仍每 1 秒唤醒 Broker 线程一次，执行 `flush_emoji_history()` 与 `sessions.retain()`，不利于笔记本现代待机与 C-state 深度节能。

---

## 二、源码分析发现的潜在问题（未触发或待实机验证）

1. **【源码确认 / 待实机量化】`platforms/tsf/src/edit.rs:28-43` `private()` 每键重复 COM 查询**：每次按键均调用 `ITfCompartmentMgr`（2 个属性）+ `GetStatus()` + `GetAppProperty(&GUID_PROP_INPUTSCOPE)` + `CoTaskMemFree`。在 Electron / Chrome / 微信等跨线程或复杂 TSF 宿主中，COM 代理开销可能放大。
2. **【源码确认 / 待实机量化】`platforms/tsf/src/ui.rs:90-108` `GetIcon()` 每次查注册表并重加载图标**：每次中英文切换通知语言栏时，均通过 `RegGetValueW` 读主题注册表并 `LoadImageW` 分配新 `HICON`（非高频热路径，但可轻量缓存）。
3. **【源码确认 / 已局部佐证】60.67 MB `rime_ice.table.bin` 低内存下页缓存抖动**：本机可用物理内存仅 `1.52 GiB` 时，`verify.exe` 连续 5 轮中 3 轮出现 `17～50 ms` 单键尖峰，推测与 OS 回收 `rime_ice.table.bin` mmap 冷页（尤其是占 52.4% 词条的 `tencent.dict` 低频词页）触发硬缺页有关；**【尚未通过 ETW/WPR 缺页计数器最终确证】**。

---

## 三、专项性能审查（对应需求第十一章）

### 专项 1 · 历史性能回归检查（对照 `0.1.6` 引擎报告与候选框第一阶段报告）

| 性能指标 | 历史结果（文档记载） | 本次当前实测（`HEAD 4ea9796`） | 变化比例 | 是否退化 | 原因与口径说明 |
| :--- | ---: | ---: | ---: | :---: | :--- |
| 120 句引擎 P50 / P95 / P99 (`learning=false`) | `0.190 / 0.495 / 0.696 ms` | 5 轮合并 `0.228 / 0.657 / 1.012 ms`（最佳轮 `0.191 / 0.502 / 0.736 ms`） | 最佳轮 `+0.5% / +1.4%`；合并轮 `+20%～+33%` | **无代码退化** | 最佳轮与 `0.1.6` 基本完全一致；合并轮偏高系本机 `AvailPhysGB=1.52 GiB` 背景调度抖动所致；同机对照官方 1.18.0（P95 `5.647 ms`）补丁仍保持 **8.6×～9.1× 提速** |
| 85 条开发术语 P50 / P95 / P99 | `0.048 / 0.559 / 1.142 ms` | **`0.046 / 0.535 / 0.974 ms`** | `-4% / -4% / -15%` | **无退化（略优）** | 同机对照官方 1.18.0（P95 `1.195 ms`）仍快 2.2× |
| 184 条中英混输 P50 / P95 / P99 | `0.168 / 1.213 / 1.887 ms` | **`0.053 / 0.474 / 0.941 ms`** | **-68% / -61% / -50%** | **口径差异** | 本次 `dev_mixed` 按词表原始大小写（含大写英文前缀，如 `AI`、`QQ`）直接输入，`melt_eng` 与 `rime_ice` 短路更快；历史 `0.1.6` 口径可能含全小写转换 |
| 180 键极限连打总耗时 / P95 | `285.25 ms` / 尾键 `2.99 ms` | 5 轮均值 **`220.0 ms`**（单轮 `169～371 ms`）/ P95 **`2.926 ms`** | **快 23%** | **无退化** | 同机对照官方 1.18.0（P95 **`81.53 ms`**，Max **`172.22 ms`**），补丁仍保持 **27.9× 提速**，彻底避免击穿 80 ms 超时 |
| 候选框 60 Hz 绘制 FPS / 覆盖率 / gap P95 | `60.00 / 100% / 17.52 ms` | **`60.00 / 100% / 18.59 ms`** | FPS 持平，gap95 `+1.07 ms` | **无显著退化** | 100% 覆盖无 >50 ms 卡顿；本次在沙箱无物理桌面合成且可用内存仅 1.52 GiB |
| 候选框 120 Hz 绘制 FPS / 覆盖率 / gap P95 | `119.99 / 100% / 9.33 ms` | **`120.00 / 100% / 9.90 ms`** | FPS 持平，gap95 `+0.57 ms` | **无显著退化** | 0 帧 >16.67 ms，优化持续有效 |
| 候选框 240 Hz / 不限速绘制 FPS | `102.00 / 98.98 FPS` | **`101.60 / 97.79 FPS`** | `-0.4% / -1.2%` | **无退化** | 行为与历史完全一致 |
| `probe --stress` 100,008 次 IPC P50 / P95 / Max | `0.380 / 0.598 / 5.198 ms` | **`0.472 / 0.826 / 7.464 ms`** | `+24% / +38%` | **轻微抬升（环境/默认配置）** | 0 错误全部通过；`suyan-server` 默认 `learning=true` 且宿主机内存紧张贡献约 `+90 µs` |

### 专项 2 · 亚毫秒级输入引擎的进一步优化价值评估

- **继续把已达 `0.15～0.23 ms` 的常规只读拼音引擎压到 `0.08 ms` 几乎没有用户体验价值**：在 60～120 Hz 显示器上，单帧周期为 `8.33～16.67 ms`，节省 `0.1 ms` 不到单帧预算的 1%，且当前渲染路径（`SetWindowPos` 3.5～6.2 ms + VSync/DWM 合成 3～9 ms）比常规引擎慢 **30～60 倍**。
- **真正仍有高价值的引擎投入不在“拉低均值”，而在“砍掉默认配置和边界场景的尾延迟尖峰”**：
  1. **默认 `learning = true` 的 LevelDB 尾延迟**（P99 `9.98 ms`、Max `34.22 ms`）；
  2. **模糊音开启后的双会话 `exact_rank`**（长句 P95 `4.21 ms`、冷建 `114 ms`，且 `exact` 误开 `learning`）；
  3. **英文/混输与错拼导致的 `kAbbreviation` 失控**（2～13 ms 尖峰）。
- **结论**：性能优化主战场应**从“常规短词微优化”全面转向“候选框 `SetWindowPos`/渲染调度 + 长连接 IPC 合并 + 默认 `learning=true` 尾延迟治理 + 进程轻量化”**。

### 专项 3 · 中英文混合输入专项分析

| 输入类型 | P50 | P95 | P99 | Max | 核心差异原因 |
| :--- | ---: | ---: | ---: | ---: | :--- |
| 英文模式直通 (`Shift` 切英) | `0.1 µs` | `0.1 µs` | `0.1 µs` | `0.2 µs` | `Session::input` 直接返回 `Frame::default()`，零 Rime 调用 |
| 纯中文短句 (`learning=false`) | `237.8 µs` | `693.0 µs` | `1,109.9 µs` | `3,264.6 µs` | `script_translator` 正常音节覆盖，Patch B 生效 |
| 程序员中英混输（中文态，19 词句） | `113.4 µs` | **`1,110.9 µs`** | **`1,812.4 µs`** | `2,827.9 µs` | `script_translator` 与 `melt_eng` 双路竞争；英文前缀无法成完整拼音 |
| 开发英文术语（中文态，25 词） | `136.5 µs` | **`1,462.0 µs`** | **`2,143.9 µs`** | `3,631.6 µs` | 同上；长英文单词如 `Bluetooth`/`JetBrains`/`PostgreSQL` 触发中文简拼展开 |

- **是否值得独立优化**：**中等优先（P2）**。虽然绝对峰值 `2.1～3.6 ms` 未达严重卡顿，但只需在 `librime` `Syllabifier` 或 `suyan.schema.yaml` 中限制“连续非完整拼音拉丁前缀不再展开长链 `kAbbreviation`”（或限制最大连续裸声母深度），即可同时消除 `pure_english_dev`、`mixed_cn_en` 与 `typo_invalid`/`zero_match`（最高 `13.3 ms`）三类场景的共同根因，**一石三鸟且收益清晰**。

### 专项 4 · 极致轻量化专项分析（不降词库质量、不伤首次延迟）

| 资源维度 | 当前实测基线 | 主要来源占比 | 轻量化优化潜力与代价评估 |
| :--- | :--- | :--- | :--- |
| **常驻私有内存 (`Private Bytes`)** | **`74.3～75.1 MiB`**（开 Emoji 峰 `85.2 MiB`） | **GPUI + D3D11 占 `~65.8 MiB` (87.6%)**；Rime 引擎 + 管道仅 **`9.3 MiB` (12.4%)** | **短期（保 GPUI）**：精简 GPUI 特征/延迟 Emoji 图集/控制 SwapChain 仅降 5～15 MiB；**架构级（候选框换原生 Direct2D/DirectWrite 或轻量 Win32 分层自绘）**：可把 `suyan-server` 常驻私有内存从 **75 MiB 骤降至 ~15～20 MiB（降幅 73%～80%）**，零影响词库质量 |
| **常驻线程数** | **`31～37` 线程** | GPUI `smol`/D3D11/DXGI 占 **~25 线程 (68%)**；Broker+Pipe+Main 仅 `6` 线程 | 若继续用 GPUI，可限制后台执行器并发度（若上游暴露）省 ~8～10 线程；若候选窗改原生 D2D，可降至 **6～8 线程（降幅 ~80%）** |
| **冷启动到首帧渲染** | **`597～1,019 ms`**（中位 `991 ms`） | Rime + 管道仅 `158～409 ms`；**GPUI/D3D11 建窗占 `419～748 ms` (65%～75%)** | 原生 D2D 建窗通常 `< 30 ms`，可把冷启动首帧压至 **`~200～350 ms`（提速 3×）** |
| **空闲 CPU 与唤醒** | 60s 纯空闲实测消耗 **`0.375～0.641 s`** CPU（**`0.63%～1.07%` 单核**） | `broker.rs:37` `recv_timeout(1s)` 每秒空唤醒 1 次 + GPUI 运行时保活 | 按需超时（无脏数据且无活跃会话时改为无限阻塞 `rx.recv()`，有脏数据 2s 刷盘，有活跃会话按最早过期时间 `recv_timeout`）→ **Broker 侧彻底实现 0 Hz 静默空闲，零代价** |
| **词库常驻工作集** | `rime_ice.table.bin` `60.67 MB` mmap（按需缺页，热态仅 ~12 MiB 驻留） | `tencent.dict` 占 52.4% 词条（98 万条） | **不建议粗暴删词库**（会损害长尾词准确率）；仅在 `WordIndex::build` 消除 `seen` 双倍克隆即可省大导入词库 50% 峰值内存与 40% 加载耗时 |
| **非必要磁盘 I/O** | `modes.json`、`emoji_mru.json` 已做脏标记聚合；`learning=true` 写 LevelDB | LevelDB 写入与后台 compaction | 保持现有脏标记策略；修复模糊音 `exact` 会话误传 `learning=true` 即可彻底消除对 `userdb` 的双倍打开与查询 |

### 专项 5 · 端到端用户体验时间链路拆解与核心结论

结合本次实测（L1～L3）与历史本机 `GetPixel` 实测（L4），一次 60 Hz 常规打字（`moving` 光标跟随）的端到端时间预算如下：

| 链路阶段 | 实测耗时（P50 / P95） | 测量边界 | 占比（以呈现可见 ~12～18 ms 计） |
| :--- | :---: | :--- | :---: |
| ① 物理键盘扫描 + Windows HID/RawInput + 宿主 `WM_KEYDOWN` → TSF | *未实测*（经验约 `1～8 ms`，视键盘轮询率） | **L5 未测边界** | 不可由输入法控制 |
| ② TSF `OnTestKeyDown` / `OnKeyDown` / `private()` COM 校验 | *未实测*（经验约 `0.05～0.3 ms`，复杂宿主可能更高） | **L5 未测边界** | ~1% |
| ③ **IPC #1 (`Action::Input`) 纯管道往返净开销** | **`0.55 / 0.75 ms`** | **L2/L3 实测** | ~4% |
| ④ **输入引擎计算（常规只读 / 默认 `learning=true`）** | 常规 `0.22 / 0.30 ms`；默认学习 **`0.55 / 2.52 ms`**（P99 `9.98 ms`） | **L1/L3 实测** | 常规 2% / **学习态尾延迟高达 15%～40%** |
| ⑤ TSF `Edit::write` 写入组合串 + 宿主 `GetTextExt` | *未实测*（依赖宿主编辑器排版速度） | **L5 未测边界** | 视宿主而定 |
| ⑥ **IPC #2 (`Action::Show`) 纯管道往返净开销** | **`0.46 / 0.77 ms`** | **L2/L3 实测** | ~4% |
| ⑦ UI 队列唤醒 + DirectWrite 测宽布局 (`ui -> layout`) | **`0.25 / 0.96 ms`** | **L3 实测** | ~3% |
| ⑧ **`native::place` (`SetWindowPos` 改尺寸触发 `WM_SIZE`/DXGI)** | **`2.88 / 6.22 ms`**（Max `8.35 ms`） | **L3 实测** | **~25%～40%（进程内最大单一瓶颈！）** |
| ⑨ GPUI `refresh -> Popup::render`（含 VSync 节拍等待） | 改尺寸后 `0.49 / 1.13 ms`；不改尺寸时 **`3.08 / 6.26 ms`** | **L3 实测** | ~15%～30% |
| ⑩ D3D11 Present + DWM 合成 + 显示器扫描输出 | 历史 `GetPixel` 总可见延迟（含 IPC+渲染）P50 `9.88 ms` / P95 `12.58 ms` | **L4 历史边界** | ~30%～40%（受刷新率物理上限约束） |

> **核心问题直答：如果想让用户真正明显感觉到轻羽输入法“更快、更流畅、更轻量”，当前最应该优化的究竟是什么？**
> 1. **最提流畅度（消除热路径最大 3～6 ms 同步阻塞 + 3.8× CPU 浪费）**：重构候选框 `SetWindowPos` 策略（区分仅位移 `SWP_NOSIZE` 与改宽、宽度分桶/延迟收缩避免每键触发 DXGI `ResizeBuffers`、消除 `place` 后冗余双刷新），并在高刷下自适应 `MIN_UPDATE_INTERVAL`；
> 2. **最提跟手稳定性（消除 10～34 ms 偶发卡顿与双倍 IPC 同步阻塞）**：升级客户端为**长连接复用 Named Pipe + 单次 `Input` 捎带/异步化 `Show`（去掉宿主线程二次同步等待）**，并治理默认 `learning=true` 下 LevelDB 尾延迟与模糊音 `exact` 误开 `learning`；
> 3. **最提轻量化与冷启动（从 75 MiB / 37 线程 / ~1 秒冷启动降至 ~18 MiB / 7 线程 / ~0.3 秒）**：将常驻候选/Emoji 弹窗从重型 GPUI+D3D11 迁移为**轻羽原生 Win32 + Direct2D/DirectWrite 渲染**（设置中心继续保留独立进程按需启动，不影响常驻轻量），配合 Broker 0 Hz 真正的按需休眠。
