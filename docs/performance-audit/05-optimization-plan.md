# 05 · 性能优化方案与分阶段实施路线

> **声明**：以下全部预计收益均基于本次实测数据推算，明确标注理论上限与估算依据，**未将理论收益表述为已实测达成的提升**。所有方案均遵循“不牺牲输入准确率、候选质量、输入完整性、稳定性与宿主兼容性”的红线。

## 一、明确无需继续优化的模块（避免无效工程投入）

| 模块 | 当前实测表现 | 无需优化的依据 |
| :--- | :--- | :--- |
| **常规只读拼音引擎（`learning=false, fuzzy=false`）** | 120 句 P50 `0.228 ms` / P95 `0.657 ms`；短词 `0.06～0.17 ms` | 经 `0.1.6` Patch A+B 优化后已处于深亚毫秒级，距 80 ms 超时线有 >100× 余量，继续微调对肉眼体验无任何感知增益 |
| **IPC JSON 序列化协议（`serde_json`）** | `Request + Frame` 编解码总计 P50 **`4.0～4.6 µs`** | 仅占单次 IPC 延迟（`353～562 µs`）的 **1.1%**，换成二进制协议最多省 ~3 µs，却损失跨版本调试可读性与向后兼容弹性 |
| **同页高亮导航（`Up`/`Down`）与翻页（`Next`/`Prev`）引擎逻辑** | 同页 P50 **`1.1 µs`**，翻页 P50 **`5.5 µs`** | 零 Rime 重算已到位，毫无优化必要 |
| **候选文本 DirectWrite 测宽（`measure_candidates`）** | 60 Hz 固定/移动锚点 `layout` P50 **`0.18 ms`** / P95 **`0.29 ms`** | 仅在候选变化时触发，占比不足 4%，无需引入复杂全局字宽缓存 |
| **主词库体量精简（删减 `tencent.dict` 等）** | `rime_ice.table.bin` 60.67 MB mmap，热态常驻工作集仅 ~12 MiB | 删减词库会直接伤害长尾词与日常准确率，得不偿失 |

---

## 二、优化方案总览与优先级排序

> **严重度 vs 实施优先级说明**：本次审计未发现 **P0 级严重阻塞或持续资源泄漏**（15 分钟持续高压与多轮显隐零内存/句柄/GDI/USER 泄漏，常规输入零丢字）。全部优化聚焦 **P1（高收益关键路径）**、**P2（中收益/边界体验改善）** 与 **P3（架构级极致轻量化/长期演进）**。

| 编号 | 优先级 | 问题严重度 | 优化项 | 当前表现 | 预计收益（估算范围） | 开发成本 | 实施风险 |
| :--- | :---: | :---: | :--- | :--- | :--- | :---: | :---: |
| **OPT-01** | **P1** | High | 候选框 `SetWindowPos` 分离位移/改尺寸 + 宽度防抖分桶 + 消除冗余刷新 | `place` P50 `2.88 ms` / P95 `6.22 ms`；移动锚点 CPU `0.511` 核 | 60 Hz 移动打字 `place` 降 **60%～85%**（P95 降至 `< 1.2 ms`），CPU 降 **40%～60%**，120 Hz 移动覆盖率重回 **99.5%+** | 低（1～2 天） | 低 |
| **OPT-02** | **P1** | Medium-High | 客户端持久化长连接 Named Pipe + 合并/异步化 `Show` + 服务端并发抗压 | 每键 2 次建链 `~1.0 ms`；4 并发起失败，8 并发失败率 `97%` | 单键 IPC 宿主阻塞从 `1.25～1.47 ms` 降至 **`0.15～0.35 ms`**（降 **70%～85%**）；8～12 并发失败率降至 **`0%`** | 中（2～3 天） | 中低 |
| **OPT-03** | **P1** | High | 默认 `learning=true` LevelDB 尾延迟治理 & 模糊音 `exact` 会话关闭 `learning` + 条件跳过 | `learning=true` P99 `9.98 ms` / Max `34.2 ms`；全模糊音长句 P95 `4.21 ms` | 模糊音 `exact` 省 **100%** 冗余 userdb 打开与约 **35%～50%** 模糊音延迟；`learning=true` 尾延迟需结合 LevelDB 缓存实验验证（预计 P99 降 **40%～70%**） | 低～中（1～2 天） | 低 |
| **OPT-04** | **P1** | Low | Broker 空闲态按需超时休眠（消除 1 Hz 周期空唤醒） | 空闲每秒唤醒 1 次（`recv_timeout(1s)`） | 空闲唤醒频率从 **1 Hz → 0 Hz**（省电、零无效调度） | 极低（0.5 天） | 极低 |
| **OPT-05** | **P2** | Low-Medium | 自适应高刷 `MIN_UPDATE_INTERVAL`（支持 144/165/240 Hz） | 144 Hz 触发 7 ms 合并致覆盖率跌至 `90.8%`、`b2r95` 翻倍至 `10.7 ms` | 144/165 Hz 覆盖率升至 **98%～100%**，`b2r95` 降回 **`5～6 ms`** | 极低（0.5 天） | 极低 |
| **OPT-06** | **P2** | Medium | `Syllabifier` 英文前缀/全裸声母剪枝扩展与 `len=7..8` 边界平滑 | 英文/混输 P95 `1.1～1.5 ms`；错拼 Max `13.3 ms`；`len=8` 尖峰 `2.6 ms` | 混输/英文 P95 降 **40%～60%**；错拼/无匹配 Max 降 **60%～80%** | 中（2 天） | 中（需 0 差异回归） |
| **OPT-07** | **P2** | Low-Medium | Emoji 目录预编译/轻量化与增量前缀过滤 | 冷开 `25.7 ms`；搜索 P95 `1.61 ms` / Max `26.4 ms` | 冷开降至 **`< 4 ms`**；搜索 P95 降至 **`< 0.25 ms`**（降 **80%+**） | 低（1 天） | 极低 |
| **OPT-08** | **P2** | Low | `WordIndex::build` 消除 `HashSet` 双份克隆与异步懒加载 | 10 万导入词耗时 `338 ms` 且双倍峰值内存 | 10 万词加载降 **45%～60%**，峰值内存减半 | 极低（0.5 天） | 极低 |
| **OPT-09** | **P3（架构级）** | High（轻量化核心） | 常驻候选框/Emoji 弹窗从 GPUI+D3D11 迁移至原生 Win32 + Direct2D/DirectWrite（设置中心保持独立） | 常驻 Private **`75 MiB`**、**`37` 线程**、冷启动首帧 **`~991 ms`** | 常驻 Private 降至 **`15～22 MiB`（-73%）**、线程降至 **`6～8`（-80%）**、冷启动首帧降至 **`200～350 ms`（-65%）**、且彻底消除 GPUI `SetWindowPos` 重建 SwapChain 问题 | 高（1～2 周） | 中（UI 视觉与高 DPI 需全量复测） |

---

## 三、逐项详细优化方案设计

### OPT-01 · 候选框 `SetWindowPos` 几何变更分级与宽度防抖（P1）
- **当前实现**：`apps/src/bin/suyan-server.rs:199-256`、`apps/src/native.rs:39-52`。无论仅位置 `(x,y)` 变化还是尺寸 `(w,h)` 变化，均统一执行 `SetWindowLongPtrW(GWLP_HWNDPARENT)` + `SetWindowPos(HWND_TOPMOST, x, y, w, t, SWP_NOACTIVATE|SWP_SHOWWINDOW|SWP_NOOWNERZORDER)`，结束后再调 `w.refresh(); cx.notify();`。
- **存在问题**：每敲一个字母宽度微变 1～30 px 即触发同步 `WM_SIZE` 与 D3D11 `ResizeBuffers`（实测 `2.88～6.22 ms`）；即使仅位移未改宽，未传 `SWP_NOSIZE` 也会触发额外非必要重算；`GWLP_HWNDPARENT` 与 `HWND_TOPMOST` 在窗口已显示且 owner 未变时重复设置。
- **推荐实现**：
  1. **分离 `SWP_NOSIZE` / `SWP_NOMOVE` / `SWP_NOZORDER`**：记录上次实际窗口 `(owner, x, y, phys_w, phys_h)`。仅当 `owner` 变化时才调 `SetWindowLongPtrW(GWLP_HWNDPARENT)`；窗口已可见且仅位置变化时传 `SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE`（零 `WM_SIZE`、零 SwapChain 重建！）。
  2. **候选面板宽度“向上取整分桶 + 延迟收缩”（仅当窗口透明/自绘支持，或对固定容器预留 32～48 px 桶宽并右对齐透明底，若不透明圆角窗则采用“仅当 `w` 或 `h` 真实变化时才去 `SWP_NOSIZE`”，并在 `native::place` 仅在首次显示或尺寸未变时手动 `refresh`）**：注意不透明圆角窗若放大外框会出现空白边距，因此**不留黑/白边的前提下**：
     - 方案 A（零视觉差异）：首先把“仅位移”与“改尺寸”拆开；其次检查 GPUI `SetWindowPos` 触发 `WM_SIZE` 是否已自动绘制一帧——若是，跳过 `place()` 之后冗余的 `w.refresh(); cx.notify()` 双重触发；再次在光标连续打字时，锚点跟随策略可改为**“按组合串起始位置锚定（多数主流输入法如微软拼音/微信输入法均锚定 preedit 起点而非随每键右移光标）”**！
     - **关键洞察**：看 `platforms/tsf/src/edit.rs:103-105`：`let range = comp.GetRange()?; view.GetTextExt(ec, &range, &mut rect, ...)`——`rect.left` 在多数单行编辑器里就是组合串左端，本就不随每键右移；若某些宿主返回光标位置导致 `left` 抖动，稳定锚定组合串起点即可直接把移动锚点退化为固定锚点，再叠加跳过冗余 `SetWindowLongPtrW`/`w.refresh()`。
- **收益估算依据**：本次 E1/E2 实测 `highlight`（无 `SetWindowPos`）CPU 仅 `0.133` 核 vs `moving` `0.511` 核，`place` 占 `broker_to_render` 的 64%～67%。分离 `SWP_NOSIZE` + 消除 `place` 后冗余二次渲染预计降低 `place` 延迟 **30%～60%**（若配合原生 D2D 透明分层窗 + 宽度滞后收缩则可降 **80%+**）。
- **准确率 / 兼容性 / 回滚**：对输入准确率 **0 影响**；需验证多显示器跨 DPI 与微信/VS Code/Chrome 候选跟随；单文件局部改动，可按 commit 一键回退。

### OPT-02 · 客户端长连接 Named Pipe + 协议复用与服务端并发扩容（P1）
- **当前实现**：`crates/core/src/ipc.rs:76-131`、`crates/core/src/peer.rs:22-42`、`apps/src/broker.rs:13-30`、`platforms/tsf/src/edit.rs:78,117`。
- **存在问题**：每次 `Input` 和每次 `Show` 均新建/校验/销毁命名管道（`353～562 µs × 2 ≈ 1.0 ms`）；4 个服务端监听线程在 ≥4 并发时因 `ERROR_PIPE_BUSY` 与 1 次重试直接崩溃（8 并发失败率 97%）。
- **推荐实现**：
  1. **TSF `State` 内缓存长连接管道句柄（Per-Thread / Per-State Persistent Pipe）**：首次 `Focus` 打开管道并执行**一次** `peer::verify(pipe)`，后续 `Input`/`Show`/`Hide`/`Blur` 直接在已验证句柄上执行 `TransactNamedPipe`（复用同一个预创建的手动重置 `Event` 句柄，零 `CreateFileW`、零重复 `OpenProcess`/`QueryFullProcessImageNameW`、零重复 `CreateEventW`）。若发生 `ERROR_BROKEN_PIPE`/`ERROR_PIPE_NOT_CONNECTED` 自动重连一次。
  2. **服务端改为“每连接循环读-处理-写”或重叠 I/O（Overlapped IOCP / 16 监听实例）**：避免每条请求都重建 `CreateNamedPipeW` 与调用阻塞式 `FlushFileBuffers`（消息模式管道 `WriteFile` 即可被客户端 `TransactNamedPipe` 完整读取，关闭前再 flush）。并将 `CreateNamedPipeW` 实例上限由 `8` 提至 `PIPE_UNLIMITED_INSTANCES`（或 32），客户端 `ERROR_PIPE_BUSY` 采用退避重试（如最多 3 次 × 10 ms，总计不超预算）。
  3. **消除 `Action::Show` 同步等待或与 `Input` 合并**：当 TSF 已知上一次 `Anchor` 未变（例如同页 `Up`/`Down`/翻页时组合串未改，无需重查 `GetTextExt`！）时，直接在 `Action::Input` 中携带 `Option<Anchor>` 或由 Broker 自动沿用当前锚点触发 `Display::Show`，将每键 2 次 IPC 压为 **1 次 IPC**；常规输入 `Action::Show` 亦可在长连接上采用无需回包或极简 8 字节 ACK。
  4. **消除双端 32 KB 栈清零**：用 `MaybeUninit<[u8; LIMIT]>` 或持久复用的 `Vec<u8>`（避免每次 `memset(32768)`）。
- **复杂度与收益估算**：单次内核交互从 ~9 次 syscall 降至 **1 次 `TransactNamedPipe`**。Windows 本地复用的 Named Pipe 单次往返通常在 **`30～80 µs`**，预计单键宿主 IPC 阻塞从 `1.25～1.47 ms` 降至 **`0.15～0.35 ms`（降幅 70%～85%）**；并发 8～12 客户端失败率从 `97%` 降至 **`0%`**。
- **风险与回滚**：需严格维护长连接断线重连与协议版本号兼容（保留 v1 短连接回退分支以兼容旧版已加载 TSF DLL，避免无需重启升级时失联！）。

### OPT-03 · 默认 `learning=true` LevelDB 尾延迟治理 & 模糊音 `exact` 会话精简（P1）
- **当前实现**：`crates/engine/src/lib.rs:125,179-230`、`resources/suyan.schema.yaml:24`、`patches/librime-1.18.0/`。
- **存在问题**：
  1. `lib.rs:125`：`let exact = if cfg.fuzzy_mask()!=0 { unsafe { sy_new(0, cfg.learning.into()) } } else { 0 };` — `exact` 会话**从不执行 `sy_pick` 学习**，却按 `cfg.learning` 挂载了 `rime_ice.userdb`！
  2. `lib.rs:179-205`：`exact_rank()` 在每键都向 `exact` 发送按键并提取首词，即使主会话 `raw` 中**根本不包含任何模糊音相关声韵母**（例如开启 `n↔l` 模糊音时输入 `zhege`，完全没有 `n`/`l`）！
  3. 默认 `learning = true` 时，主会话 `UserDictionary::Lookup` 在长前缀上反复对 LevelDB 做范围扫描，实测 P99 飙升至 **`9.98 ms`**、Max **`34.22 ms`**（对比 `learning = false` 的 `0.57 ms / 1.10 ms` 慢 17～31 倍）。
- **推荐实现**：
  1. **零风险立即可做（模糊音 `exact` 优化）**：
     - `lib.rs:125` 明确传入只读 `sy_new(0, 0)`（注意：需先在单元测试核对是否会影响模糊音模式下已学习词频的置顶排序，若依赖 userdb 词频则保留读取但跳过写；如仅需判断“严格拼写最优词”则只读足够，需补充 A/B 正确性测试确认！）；
     - 依据 `fuzzy_mask` 做 O(N) 字节快检：若 `raw` 不含任何已启用模糊规则涉及的字母（如 `mask=4` 不含 `n`/`l`、`mask=1` 不含 `z`/`c`/`s`、`mask=2` 不含 `n`），直接短路返回 `0`，跳过整个 `exact` 会话驱动！
  2. **LevelDB `userdb` 尾延迟治理（需补测验证收益）**：
     - 在 `librime` 侧核查 `LevelDb` 打开参数（`block_cache` 大小、`write_buffer_size`、是否同步 `sync` 写盘）；若未开启足够 `block_cache` 或存在高频小范围 iter 缺页，适度增大只读块缓存（如 2～4 MiB）并避免热路径同步 `fsync`，或对 `UserDictionary::Lookup` 限制仅在 `kNormalSpelling` / 完整前缀查询（避免对碎片简拼顶点扫 LevelDB）。
- **收益估算依据**：模糊音按掩码短路在常规无模糊字母输入上直接省去 100% 第二会话调用（实测双会话带来 `+180%～+250%` 延迟）；LevelDB 调优目标将默认 `learning=true` 的 P99 从 `9.98 ms` 压至 `< 2.5 ms`（需通过补充实验确认精确数值）。
- **准确率与风险**：模糊音按规则字母快检 100% 数学等价，零准确率损失；LevelDB 限制查询策略需用真实用户词库做候选排序 0 退化验收。

### OPT-04 · Broker 空闲期按需超时休眠（消除 1 Hz 空唤醒）（P1）
- **当前实现**：`apps/src/broker.rs:37-47` 固定 `rx.recv_timeout(Duration::from_secs(1))`。
- **推荐实现**：
  ```rust
  let wait = if dirty || emoji_history_dirty() {
      Some(Duration::from_secs(2))
  } else if let Some(next_expire) = earliest_non_shown_expiry(&sessions, shown) {
      Some(next_expire.saturating_duration_since(Instant::now()))
  } else {
      None // 完全空闲：调用 rx.recv() 无限阻塞，0 Hz 唤醒！
  };
  ```
- **预计收益**：空闲期 Broker 唤醒从 `1 次/秒` 降至 **`0 次/秒`**，零内存/功能/延迟代价，10 行代码，极低风险。

### OPT-05 · 高刷屏自适应 `MIN_UPDATE_INTERVAL`（P2）
- **当前实现**：`apps/src/bin/suyan-server.rs:147` 硬编码 `const MIN_UPDATE_INTERVAL: Duration = Duration::from_millis(7);`。
- **推荐实现**：通过 `GetMonitorInfoW` + `EnumDisplaySettingsW(szDevice, ENUM_CURRENT_SETTINGS)` 缓存当前显示器刷新率 `hz`，计算合并间隔 `interval = ((1000.0 / hz.clamp(60, 240) as f64) * 0.80).clamp(2.5, 7.0) ms`（120 Hz → `6.6 ms`，144 Hz → `5.5 ms`，165 Hz → `4.8 ms`，240 Hz → `3.3 ms`），同时避免短睡眠用 `std::thread::sleep` 跨越 15.6 ms 粗粒度时钟（配合 `timeBeginPeriod(1)` 仅在合并等待期间短时启用或使用高精度 `CreateWaitableTimerExW(CREATE_WAITABLE_TIMER_HIGH_RESOLUTION)`）。
- **预计收益**：144 Hz 覆盖率由 `90.8%` 提至 **`98%～100%`**，`broker_to_render` P95 由 `10.7 ms` 降回 **`5～6 ms`**。

### OPT-06 · `Syllabifier` 英文前缀/全裸声母剪枝与 `len=7..8` 平滑（P2）
- **当前实现**：`patches/librime-1.18.0/0002-syllabifier-per-vertex-dominance.patch`。
- **推荐实现**：
  1. 在 `Syllabifier::BuildSyllableGraph` 中增加“连续仅由 `kAbbreviation` 覆盖的最大长度上限（例如超过 6 个连续裸辅音/非完整音节不再做全组合 `Table::Query` 展平，或当输入含大写字母/已由 `melt_eng` 完整前缀匹配时抑制 `script_translator` 的纯 `kAbbreviation` 乱码造句）”；
  2. 评估将 Patch B 阈值由 `farthest > 8` 细化为“当 `[0..farthest-1]` 已存在纯 `kNormalSpelling` 完整覆盖且 `farthest >= 6` 时即启用逐顶点支配剪枝”（严格保留 `gaq`/`beijdx` 等非纯完整前缀的短简拼逻辑）。
- **预计收益**：消除 `Bluetoothshebei`/`JetBrainschajian`（2～3 ms）乱码造句、`typo_invalid`/`zero_match`（10～13 ms）及 `sentences_120` `len=8` 尖峰（2.6 ms）；**必须通过全量短简拼（`nh/zg/zgc/bjdx/beijdx/bjdaxue/gaq`）与 120 句/85 开发词/184 混输词 0 差异回归**。

### OPT-07 · Emoji 索引轻量化与增量过滤（P2）
- **当前实现**：`crates/engine/src/emoji.rs:63-178, 346-369`。
- **推荐实现**：
  1. 预生成静态小写化名称/倒排首字母桶（或将 `aliases` 按首字符分桶），消除冷开时 `HashMap`/`HashSet` 2048 扩容与 1,900 次 `String` 堆分配（冷开 `25.7 ms → < 4 ms`）；
  2. 追加字符（`push_query`）时仅在**上一轮 `self.matches` 子集**内二次过滤（增量缩小搜索集，从 ~1,900 项骤降至几十项），并将 `mru` 转为 `[u8; 2048]` 静态查表替代内循环 `mru.iter().position()`；
  3. 仅对前 `EMOJI_PAGE_SIZE * 2` 做部分排序（`select_nth_unstable`）或缓存页切片，避免每次都全量排序与克隆 `Vec<u16>`。
- **预计收益**：搜索 P95 从 `1.61 ms` 降至 **`< 0.20 ms`（降幅 > 85%）**，冷开 `< 4 ms`。

### OPT-08 · `WordIndex::build` 零冗余克隆与非阻塞加载（P2）
- **当前实现**：`crates/engine/src/lib.rs:47-65`。
- **推荐实现**：移除 `seen: HashSet<(String, String)>`，直接基于 `words.entry(key).or_default()` 检查 `list.iter().any(|v| v == &value)`（同一简码下词条极少，一般 1～5 条，线性查重零内存分配），避免 100% 的 `(key.clone(), value.clone())` 堆分配！对大导入文件启动时可采用与 `Reload` 相同的后台线程异步构建并热切换 `Rc<WordIndex>`。
- **预计收益**：10 万条导入词加载耗时从 `338 ms` 降至 **`~140–180 ms`**，峰值内存直接减半，且冷启动不再被大词库阻塞。

### OPT-09 · 架构级极致轻量化：候选框/Emoji 弹窗迁移至原生 Win32 + Direct2D/DirectWrite（P3）
- **当前实现**：`apps/src/bin/suyan-server.rs` 依赖完整 GPUI + D3D11 + `smol` 线程池（常驻 Private `75 MiB`、`37` 线程、冷启动建窗 `~634 ms`）。
- **设计思路**：
  - **独立解耦**：`suyan-settings.exe`（设置中心）和 `suyan-playground.exe` 本就是按需启动、关闭即退出的独立进程，完全保留现状；
  - 仅将 24 小时常驻后台的 **`suyan-server.exe` 候选框 + Emoji 8×5 网格**替换为纯 Rust `windows-rs` 调用 **Direct2D (`ID2D1HwndRenderTarget` / `ID2D1DeviceContext` + DirectComposition) + DirectWrite** 渲染（约 600～900 行代码）。
  - 结合 DirectComposition 透明层 + 预分配大画布/按需剪裁，**彻底消除 `SetWindowPos` 改宽触发的 SwapChain 重建**，并支持亚毫秒级窗口更新与原生高 DPI 清晰字体/彩色 Emoji（`D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT`）。
- **预计收益（基于本次实测基线推算）**：
  - 常驻 Private Bytes：`75 MiB` → **`15～22 MiB`（-73%～-80%）**；
  - 常驻线程数：`37` 线程 → **`6～8` 线程（-80%）**；
  - 冷启动到首帧渲染：`~991 ms` → **`~200～350 ms`（-65%～-75%）**；
  - `suyan-server.exe` 安装包体积：`14.14 MB` → **`< 2.5 MB`（-82%）**。
- **风险与代价**：开发工作量约 1～2 周，需完整验收浅色/深色主题、圆角阴影、多行折行、鼠标悬停/点击、Emoji 彩色渲染、多显示器跨 DPI 与高刷表现。可通过 Cargo feature flag（`--features native-popup` / `gpui-popup`）并行并存，确认零退化后再切换默认，随时可回退。

---

## 四、分阶段实施路线

### 第一阶段：低风险、高收益“速赢”优化（预计 3～4 天）
1. **OPT-04**：Broker 空闲态 0 Hz 按需休眠（0.5 天）；
2. **OPT-05**：高刷屏自适应 `MIN_UPDATE_INTERVAL` + 高精度等待定时器（0.5 天）；
3. **OPT-03（前半）**：模糊音 `exact` 会话按掩码字符快检短路 + 只读评估（0.5 天）；
4. **OPT-01**：候选框 `SetWindowPos` 分离 `SWP_NOSIZE`/`SWP_NOZORDER`、跳过重复 `GWLP_HWNDPARENT` 与冗余双刷新（1～2 天）；
5. **OPT-08**：`WordIndex::build` 消除 `seen` 双倍克隆（0.5 天）。

### 第二阶段：核心关键路径与尾延迟治理（预计 4～6 天）
1. **OPT-02**：TSF 持久化长连接 Named Pipe + `peer::verify` 建链一次验证 + 服务端并发扩容与 `Show` 合并/减往返（2～3 天）；
2. **OPT-03（后半）**：默认 `learning=true` LevelDB `userdb` 尾延迟剖析与块缓存/查询优化（1～2 天）；
3. **OPT-06 & OPT-07**：`Syllabifier` 英文/全裸声母剪枝扩展与 Emoji 增量搜索优化（2～3 天）。

### 第三阶段：有充分数据支撑的架构级极致轻量化（预计 1～2 周，可选）
1. **OPT-09**：以 Feature Flag 实现原生 Win32 + Direct2D/DirectWrite/DirectComposition 候选与 Emoji 弹窗，完成视觉、高 DPI、120/144/240 Hz 渲染与多宿主兼容对比验收后替换常驻服务内的 GPUI 弹窗。

### 第四阶段：持续性能监控与回归防护（见 `06-regression-plan.md`）
1. 将 `learning=true`、`fuzzy=true`、混合语料、IPC 并发、移动锚点渲染与 15 分钟稳定性纳入发版前门禁脚本与 CI 基线追踪。
