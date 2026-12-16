# 01 · 项目架构与性能关键路径分析

## 1. 总体进程与线程拓扑

轻羽输入法（`suyan-ime` / Plume IME `v0.1.10`）采用 **进程内轻量 TSF 代理 + 独立本地后台服务（Engine + GPUI Popup）** 的经典双进程架构，通过 Windows Named Pipe 同步通信：

```mermaid
flowchart LR
  subgraph Host["宿主应用进程（记事本 / VS Code / Chrome 等，UI 主线程）"]
    TSF["suyan_tsf.dll / suyan_tsf32.dll\nITfKeyEventSink + ITfEditSession"]
    SINK["隐藏消息窗 HWND_MESSAGE\n接收鼠标点击/Emoji命令"]
  end

  subgraph IPC["Windows Named Pipe\n\\\\.\\pipe\\SuyanIME-89d31d3e-v1-{sid}"]
    P1["RPC #1: Action::Input(Key)"]
    P2["RPC #2: Action::Show(Anchor)"]
  end

  subgraph Server["suyan-server.exe 后台服务进程（实测常驻 31～37 线程）"]
    PW["4 × Pipe Listener 线程\nCreateNamedPipeW / ReadFile / WriteFile / FlushFileBuffers"]
    BR["Broker 单线程事件循环\nmpsc::sync_channel(16)\n持有 Rime Engine 与全部 Session"]
    RIME["librime 1.18.0 (Patched A+B)\n60.67 MB rime_ice.table.bin\n1.14 MB melt_eng + LevelDB userdb"]
    UI["GPUI 主线程（D3D11 + Direct2D + DirectWrite）\nasync_channel::unbounded()\n7 ms 突发合并 + Popup::render"]
    BG["GPUI/smol/D3D11 后台线程池\n（实测增加约 25 个线程）"]
  end

  TSF -->|"同步阻塞 ≤80ms"| P1 --> PW --> BR --> RIME
  RIME --> BR -->|"JSON Frame"| PW --> TSF
  TSF -->|"Write Preedit + GetTextExt\n同步阻塞 ≤80ms"| P2 --> PW --> BR
  BR -->|"try_send(Display::Show)"| UI
  UI -->|"SetWindowPos + D3D11 Present"| DWM["Windows DWM 桌面合成器"]
  UI -.->|"PostMessageW(CLICK/EMOJI)"| SINK
  UI -.-> BG
```

## 2. 核心输入完整调用链

### 2.1 按键输入 → 候选词出现（完整路径）

1. **宿主应用按键拦截（同步，宿主 UI 线程）**：
   - `platforms/tsf/src/lib.rs`: `Service_Impl::OnTestKeyDown` → `translate()` 判断英文态/CapsLock/组合键/空闲数字放行；返回 `TRUE` 声明接管。
   - `Service_Impl::OnKeyDown` → `translate()` → `State::key()` → `State::do_key()` → `State::bind()` / `State::focus()` → `ITfContext::RequestEditSession(TF_ES_SYNC | TF_ES_READWRITE)`（失败回退 `TF_ES_ASYNC`）。
2. **TSF 编辑会话前置校验（同步，宿主 UI 线程）**：
   - `platforms/tsf/src/edit.rs`: `Edit_Impl::DoEditSession` → `private()`（读取 2 个 `ITfCompartment` + `GetStatus` + `GUID_PROP_INPUTSCOPE` COM 查询）。
   - 若为无 preedit 时的 `.` / `:`，额外调用 `preceded_by_digit()` 执行 `GetSelection` + `ShiftStart(-1)` + `GetText`。
3. **IPC 往返 #1 — `Action::Input(Key)`（同步阻塞，跨进程）**：
   - `platforms/tsf/src/lib.rs`: `State::ask()` → `crates/core/src/ipc.rs`: `ipc::call_checked()`：
     - `encode()` 分配 `Vec(128)` 做 `serde_json::to_writer`；栈上清零 32 KB `reply` 缓冲；
     - `CreateFileW` 打开短连接命名管道（遇忙则 `WaitNamedPipeW(15ms)` 重试 1 次）；
     - `crates/core/src/peer.rs`: `peer::verify()` 调用 `GetNamedPipeServerProcessId` + `OpenProcess` + `QueryFullProcessImageNameW` + `CloseHandle`（每次 RPC 均执行）；
     - `SetNamedPipeHandleState` + `CreateEventW` + `TransactNamedPipe`（超时 `80 ms`，`Focus` `500 ms`，`Reload` `5000 ms`）+ `CloseHandle`。
4. **服务端 Pipe Worker → Broker 分发（同步等待，服务端）**：
   - `crates/core/src/ipc.rs`: `ipc::serve()` 4 个工作线程循环执行 `CreateNamedPipeW` → `ConnectNamedPipe` → 32 KB 栈缓冲 `ReadFile` → `GetNamedPipeClientProcessId` → `decode` → `apps/src/broker.rs` `tx.try_send()` → `recv.recv_timeout(100ms)` → `encode_reply` → `WriteFile` → `FlushFileBuffers` → `CloseHandle`。
5. **输入引擎处理与候选生成（同步，Broker 单线程）**：
   - `apps/src/broker.rs`: `start()` 主循环接收请求，检查 30s 周期维护，分发至 `Session::input(k)` (`crates/engine/src/lib.rs:256`)：
     - 若处于 Emoji 模式 → `EmojiSession::handle()` (`crates/engine/src/emoji.rs:407`)，字符变更触发 `EmojiCatalog::search()` 全表线性扫描（~1,900+ 项）与排序；
     - 若为同页 `Up`/`Down` 或第 0 页 `Prev` → 零 Rime 查询直接克隆 `self.frame` 并更新 `selected`；
     - 若为拼音字符/退格/编辑键 → FFI `sy_key()` (`crates/engine/src/adapter.c:31`) → `librime` `process_key()`：
       - `speller` → `abc_segmentor` → `Syllabifier::BuildSyllableGraph`（含 Patch B：`farthest > 8` 逐顶点支配剪枝）→ 并发/顺序翻译器：
         - `script_translator`（`rime_ice.table.bin` 60.67 MB，含 Patch A 无分配 DFS `Table::Query`；`learning=true` 时同时查询 LevelDB `rime_ice.userdb`）
         - `table_translator@english`（`melt_eng` 1.14 MB prism + 653 KB table，含 `dev_tools` + `dev_mixed`）
         - `table_translator@personal`（可选 `lyshen_personal`）
       - `uniquifier` 去重过滤。
     - `Session::snapshot(0, 0)`：
       - `sy_raw()` 读取原始编码 → 查 `WordIndex`（`HashMap<String, Vec<String>>`，含 `technical.tsv` + `phrases.tsv` + `imports/*.json`）；
       - `sy_snapshot()` (`adapter.c:39`) 第 0 页直接复用 `RimeContext.menu`（仅翻页回退 `candidate_list_from_index`）；
       - 若开启模糊音（`self.exact != 0` 且第 0 页）：调用 `exact_rank()` 增量驱动**第二个完整 Rime 会话 `self.exact`** 做严格拼写首词置顶；
       - 返回 `Frame`（并在 `input()` 末尾 `self.frame = f.clone()` 拷贝一份保存）。
6. **TSF 写入组合串与定位锚点（同步，宿主 UI 线程）**：
   - `platforms/tsf/src/edit.rs:79-118`：仅当 `commit` 非空或 `(preedit, caret)` 变化时将 UTF-8 转为 `Vec<u16>` 调用 `Edit_Impl::write()`（`StartComposition`/`SetText`/`SetSelection`）。
   - `ui::publish()` 通知 `ITfUIElementMgr::UpdateUIElement`。
   - `view.GetTextExt(ec, &range, ...)` 读取组合串屏幕坐标（失败回退 `GetGUIThreadInfo` / `GetScreenExt`）。
7. **IPC 往返 #2 — `Action::Show(Anchor)`（同步阻塞，跨进程）**：
   - 宿主线程再次执行完整 `ipc::call_checked`（重新 `CreateFileW` + `peer::verify` + `TransactNamedPipe` + `CloseHandle`）。
   - Broker 将 `Display::Show(frame.clone(), emoji_panel(), settings.clone(), anchor)` 投入 `async_channel::unbounded()` 后立即应答。
8. **候选框布局、窗口定位与 GPUI 绘制（异步于宿主线程，服务端 GPUI 主线程）**：
   - `apps/src/bin/suyan-server.rs:149-256`：
     - **7 ms 突发合并**：若距上次 `Show` 不足 `7 ms`，向 `cx.background_executor()` 派发 `std::thread::sleep(delay)`，唤醒后 `try_recv()` 排干积压仅保留最新状态；
     - `native::work_area(anchor)`（`MonitorFromPoint` + `GetMonitorInfoW` + `GetDpiForMonitor`）；
     - 若候选词/字号/工作区变化：`measure_candidates()` (`apps/src/lib.rs:20`) 对每个候选调用 DirectWrite `w.text_system().layout_line()` 测宽 → `CandidateLayout::fit()` 计算单行或多行折行尺寸；
     - 若几何位置/宽高/可见性变化：`native::place()` (`apps/src/native.rs:39`) 校验前景窗 → `SetWindowLongPtrW(GWLP_HWNDPARENT)` → **`SetWindowPos(HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE|SWP_SHOWWINDOW|SWP_NOOWNERZORDER)`**（触发同步 `WM_SIZE` 与 DXGI SwapChain 调整）；
     - 随后调用 `w.refresh(); cx.notify();` 触发 `Popup::render()` 构建 GPUI 元素树 → Direct3D11/Direct2D 渲染与提交 → Windows DWM 桌面合成 → 显示器扫描输出。

### 2.2 选词按键 → 文本上屏（完整路径）

1. 宿主接收 `Space` / `1-9` / `Numpad` / 鼠标点击（`PostMessageW(CLICK)` 到 `HWND_MESSAGE` 子类窗口 → `State::key(Key::Pick)`）。
2. `Edit::DoEditSession` → `IPC #1: Action::Input(Key::Space / Pick(k))` → `Session::choose()` → 若命中 `WordIndex` 直接 `finish()`，否则调用 `sy_pick()`（`learning=true` 时同步更新 LevelDB `rime_ice.userdb`）+ `snapshot(0, 0)`。
3. Broker 发现 `f.choices.is_empty()` 且候选框正显示 → 异步发 `Display::Hide` 给 GPUI 线程（无需宿主再发同步 `Action::Hide`）。
4. TSF `Edit::write()` 将 `commit` 转为 UTF-16 写入组合串范围 → 折叠光标至末尾 → `comp.EndComposition(ec)` → `s.end_ui()` → 宿主重绘提交后的文本。

---

## 3. 分阶段性能属性与风险矩阵

| 阶段 | 源码位置与函数 | 线程 / 进程 | 同步关键路径 | 阻塞 / 锁 / 跨进程 | 内存分配 / 拷贝 | 磁盘 I/O | 重复计算风险 | 现有测量手段 |
| :--- | :--- | :--- | :---: | :--- | :--- | :---: | :--- | :--- |
| 1. 按键拦截与翻译 | `platforms/tsf/src/lib.rs` `OnTestKeyDown`, `OnKeyDown`, `translate` | 宿主 UI 线程 | 是 | 否（仅 `GetKeyState`） | 极低 | 无 | `translate()` 在 `TestKeyDown` 与 `KeyDown` 各调一次（微秒级） | 无内置埋点 |
| 2. TSF 编辑会话与隐私检查 | `platforms/tsf/src/edit.rs` `DoEditSession`, `private` | 宿主 UI 线程 | 是 | 宿主 COM 同步锁 | 低（COM Variant） | 无 | 每键重复查询 `ITfCompartment` 与 `GUID_PROP_INPUTSCOPE` | 无内置埋点 |
| 3. IPC 短连接通信（#1 Input & #2 Show） | `crates/core/src/ipc.rs` `call_checked`, `serve`; `peer.rs` `verify` | 宿主 UI 线程 ↔ 服务端 4×Pipe 线程 | 是 | **高**：每次 `CreateFileW` + `OpenProcess` + `QueryFullProcessImageNameW` + `TransactNamedPipe` + `FlushFileBuffers`；4 线程并发上限 | **中**：双端每次 32 KB 栈清零 + JSON `Vec` + `Frame` 序列化 | 无（内核 NPFS） | **每键 2 次完整短连接建链与服务端路径校验** | `probe`, `candidate-bench`（仅计 `Input`） |
| 4. Broker 调度与状态维护 | `apps/src/broker.rs` `start` | 服务端 Broker 单线程 | 是 | **中**：单线程串行 `sync_channel(16)`；**空闲每 1 秒 `recv_timeout` 唤醒** | `Frame::clone` + `Settings::clone` 发往 UI | 30s/空闲写 `modes.json`、`emoji_mru.json` | 无明显重复计算 | `perf::mark("input"/"engine"/"queue")` |
| 5. Rime 引擎拼音切分与查词 | `crates/engine/src/lib.rs` `Session::input`, `snapshot`; `adapter.c` `sy_key`, `sy_snapshot` | 服务端 Broker 单线程 | 是 | 无跨进程（单线程无锁） | `String` / `Vec<String>` 候选拷贝 + `Frame::clone` | **`learning=true` 时读/写 LevelDB `userdb`**；词库 60.67 MB mmap 缺页风险 | 1) `len=7..8` 未触发 Patch B；2) 英文前缀触发 `script_translator` 简拼爆炸；3) 模糊音双会话 `exact_rank` | `verify.exe`, `perf::mark("engine")` |
| 6. Emoji 面板索引与检索 | `crates/engine/src/emoji.rs` `catalog`, `search`, `panel` | 服务端 Broker 单线程 | 仅 Emoji 态 | 首次 `:` 阻塞约 25.7 ms 建表 | 每键克隆 MRU + 全量 `scored` + `Vec<EmojiCell>` | 首次读 `emoji_mru.json` | 每键线性全扫 ~1,900+ 项 | 无专项脚本 |
| 7. 词库与短语索引 | `crates/engine/src/lib.rs` `WordIndex::build`; `dictionaries.rs` `load` | 启动主线程 / Reload Pipe 线程 | 启动时同步 | `Reload` 持 `loading.try_lock()` 异步构建，但启动时阻塞 `Engine::open()` | `seen: HashSet<(String, String)>` 双份克隆全部键与值 | 读取 `phrases.tsv` 与 `imports/*.json` | 跨导入文件全量重建 | 无内置埋点 |
| 8. TSF 组合串回写与光标测量 | `platforms/tsf/src/edit.rs` `write`, `GetTextExt` | 宿主 UI 线程 | 是 | 宿主编辑器排版重算（视宿主而定） | UTF-16 `Vec<u16>`（文本未变时已跳过） | 无 | 正常输入每键 `GetTextExt` | 无内置埋点 |
| 9. 候选框合并与文字测宽 | `apps/src/bin/suyan-server.rs` UI task; `apps/src/lib.rs` `measure_candidates` | 服务端 GPUI 主线程 | 视觉关键路径 | `MIN_UPDATE_INTERVAL=7ms` 在 ≥144 Hz 时触发后台线程 `sleep` | `layout_line` 每候选 `String::clone` + `Vec<f32>` | 无 | 仅候选/字号/工作区变化时重测 | `perf::mark("ui"/"layout")` |
| 10. 窗口定位与 GPUI 渲染 | `apps/src/native.rs` `place`; `suyan-server.rs` `Popup::render` | 服务端 GPUI 主线程 + D3D11/DWM | 视觉关键路径 | **极高**：`SetWindowPos` 改宽触发同步 `WM_SIZE` / DXGI `ResizeBuffers`（3.5～5.8 ms） | GPUI 元素树每帧重建 + D3D11 常驻 ~65 MiB 私有内存与 ~25 线程 | 无 | `SetWindowPos` 后再调 `w.refresh() + cx.notify()` | `perf::mark("place"/"refresh"/"render")` |

## 4. 最值得优先测量的关键路径排序

结合源码静态分析，本次压测优先聚焦以下 5 条高影响路径：
1. **视觉呈现关键路径（`place -> refresh -> render`）**：`SetWindowPos` 改尺寸导致的同步开销及 `7 ms` 合并阈值在高刷（120/144/165/240 Hz）下的行为。
2. **跨进程 IPC 短连接开销（`Action::Input` + `Action::Show` 双往返与多客户端并发）**：拆解 `serde_json` 与 Named Pipe 建链/进程校验各自占比，定位并发崩溃临界点。
3. **真实默认配置下的引擎性能（`learning=true`、`fuzzy=true`、中英混输、错拼、退格重打、长句缩放）**：补齐现有 `verify.exe`（仅测 `learning=false, fuzzy=false`）的盲区。
4. **冷启动与轻量化资源成本**：量化 GPUI + D3D11 初始化对首次弹窗延迟、常驻私有内存、线程数与空闲唤醒的影响。
5. **历史优化有效性回归**：同机复测 `librime` Patch A+B vs 官方 `1.18.0` 及候选框 60/120 Hz 渲染基线。
