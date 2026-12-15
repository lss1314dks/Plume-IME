<div align="center">

<img src="resources/icons/suyan.svg" width="64" alt="轻羽输入法 (Plume IME) 图标">

# 轻羽输入法 · Plume IME

**面向 Windows 的本地简体中文拼音输入法：无广告、打字快、高刷不掉帧，适合日常办公和写代码**

[![Version](https://img.shields.io/github/v/release/lss1314dks/Plume-IME?color=0067C0&style=flat-square)](https://github.com/lss1314dks/Plume-IME/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20(x64%20%26%20x86)-0078D6?style=flat-square)](CONTRIBUTING.md)
[![Stack](https://img.shields.io/badge/built%20with-Rust%20%2B%20GPUI%20%2B%20WebView2%20%2B%20TSF-EA580C?style=flat-square)](Cargo.toml)
[![Engine](https://img.shields.io/badge/engine-librime%201.18.0%20(Patched)-16A34A?style=flat-square)](patches/librime-1.18.0)
[![Privacy](https://img.shields.io/badge/typing-offline-0F766E?style=flat-square)](SECURITY.md)

简体中文 · [English](README.en.md) · [核心特点](#核心特点) · [性能实测](#性能实测) · [界面与功能](#界面与功能) · [安装与更新](#安装更新与源码构建) · [按键速查](#常用按键速查) · [架构与目录](#系统架构与源码目录) · [更新记录](CHANGELOG.md)

<br>

<img src="docs/preview-ui.png" width="880" alt="轻羽输入法 (Plume IME) 设置中心：左侧为浅色输入设置，右侧为深色候选外观与实时预览">

<sub>轻量设置中心：左侧为浅色「输入设置」，右侧为深色「候选外观」及实时候选栏预览（候选框与 Emoji 面板继续保持原生 GPUI 120 FPS 渲染）</sub>

</div>

---

## 核心特点

很多桌面输入法要么带悬浮条和弹窗广告，要么在写代码、聊微信之间来回切中英文很别扭，长句快打时还偶尔卡顿。**轻羽输入法（Plume IME）** 只想把日常中文输入做好：

| 特点 | 说明 |
| --- | --- |
| **干净、无打扰** | 没有悬浮工具条、没有广告弹窗、没有后台上报；未上屏拼音直接留在光标处，候选框只显示候选词 |
| **打字全程离线，更新由你决定** | 日常输入、词频学习、常用表情记录全部保存在本机；只有你手动点击「检查更新」时，才会连 GitHub 查正式版并校验 SHA-256 |
| **高刷跟手、长句不卡** | 高刷屏下候选框可持续跑在 **120 FPS**（15 分钟均值 `119.97 FPS`）；引擎长句计算 P95 仅 **`0.495 ms`**，连续快打不掉帧、不超时 |
| **顺手的中英混输与模式记忆** | 单按 `Shift` 切中英文，自动按程序记住状态（编辑器保持英文，聊天保持中文）；内置 85 条开发术语 + 184 条中英混输词，回车保留原始字母；`3.14`、`12:30` 自动半角标点 |
| **自带 Emoji 快捷面板** | 中文模式下输入 `:` 直接弹出表情面板，支持英文短码（`:smile`）和拼音（`:xiao`）搜索、分类浏览与常用记忆，`::` 直接打出冒号 |
| **词库与短语自己掌控** | 拖放导入 UTF-8 `.txt`/`.tsv` 词库（单文件最大 16 MB，纯词自动生成拼音），按文件单独存放、删除和导出；内置自定义短语编辑器，支持迁移微软拼音个人词表 |

---

## 性能实测

输入法用起来是否跟手，取决于两件事：**算得快**（按键下去马上出候选）和**画得跟上**（高刷屏上候选框刷新不掉帧、长时间连打不卡顿）。下面分别给出候选框渲染和输入引擎的实测数据，以及可复现的压测方式。

### 1. 候选框刷新与长时稳定性（Windows · 120 Hz · Release）

<p align="center">
  <a href="docs/performance-candidate-phase1.md"><img src="docs/plume-performance.svg" width="880" alt="轻羽输入法候选框性能实测：每秒更新 120 次，连续运行 15 分钟平均 119.97 FPS，覆盖率 99.97%，100,008 次按键响应 P95 为 0.598 ms，高亮可见延迟 P95 为 12.58 ms"></a>
</p>

<p align="center">
  <a href="docs/performance-candidate-phase1.md">查看完整压测报告与复测步骤</a> · <a href="docs/plume-performance.png">下载高清 PNG</a>
</p>

#### 不同输入负载下的短测对照

同机、同输入序列（循环敲入与退格 `ni` / `nih` / `niha` / `nihao` 并校验首选词），每档跑 5 秒，取 3 轮中位数。优化前候选框因属于非激活窗口，被 GPUI 默认限制在 30 Hz 上限；解除限帧并加入突发合并后：

| 更新请求频率 | 优化前绘制 | 优化后绘制 | 优化前覆盖率 | 优化后覆盖率 | 优化前帧间隔 P95 | 优化后帧间隔 P95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| **60 次/秒** | `30.20 FPS` | **`60.00 FPS`** | `50.33%` | **`100%`** | `34.36 ms` | **`17.52 ms`** |
| **120 次/秒** | `30.20 FPS` | **`119.99 FPS`** | `25.17%` | **`100%`** | `35.24 ms` | **`9.33 ms`** |
| **240 次/秒** | `30.20 FPS` | **`102.00 FPS`** | `12.58%` | **`42.50%`** | `37.19 ms` | **`15.22 ms`** |
| **不限速** | `17.60 FPS` | **`98.98 FPS`** | `1.65%` | **`8.66%`** | `125.16 ms` | **`22.16 ms`** |

> 3 轮短测期间，服务端平均 CPU 占用由 `0.371` 降为 `0.308` 个逻辑核心，工作集峰值为 `66.26 MiB`。

#### 长时压测、像素级高亮延迟与资源占用

| 测试项目 | 测试条件 | 实测结果 |
| --- | --- | --- |
| **60 次/秒多轮验证** | 每轮 30 秒 × 3 轮 | 分别绘制 `1,798 / 1,800 / 1,800` 次（覆盖率 **99.96%**）；帧间隔中位数 `16.649～16.661 ms`，P95 `17.425～17.612 ms`，P99 `17.899～18.200 ms`，无超过 `50 ms` 的卡顿 |
| **120 次/秒持续长测** | 连续运行 **15 分钟**（`108,000` 次更新） | 进入绘制 **`107,973` 次**（覆盖率 **99.97%**），平均 **`119.97 FPS`**；帧间隔 P95 **`9.104 ms`**，P99 `9.521 ms` |
| **按键请求往返（IPC）** | 连续 **`100,008` 次**按键请求 | 中位数 `0.380 ms` · P95 **`0.598 ms`** · P99 `0.721 ms` · 最大 `5.198 ms` |
| **桌面高亮可见延迟** | 独立副本、上下键交替切换高亮，通过 `GetPixel` 读取桌面像素颜色变化 | 10 次/秒（`60/60`）：中位数 `10.063 ms` / P95 `13.006 ms`<br>60 次/秒（`600/600`）：中位数 `9.883 ms` / P95 **`12.576 ms`** / 最大 `13.082 ms` |
| **内存与系统句柄** | 约 **31 分钟**连续采样 | 工作集峰值 **`66.86 MiB`**，私有内存峰值 `83.80 MiB`；结束时句柄 `484`、GDI 对象 `39`、USER 对象 `3` |
| **静默与显隐稳定性** | 静止/隐藏各 60 秒 + 逐次检查窗口可见性 | 静止与隐藏期间零多余重绘；**10,000 轮**窗口显隐测试全部通过，首次弹出不抢占焦点 |

<details>
<summary><b>展开查看候选框优化原理、测试口径与本地复测命令</b></summary>

**做了哪 3 处改动：**
1. **放开候选窗 30 Hz 限帧**：GPUI 默认对非激活窗口设置 `33,333 µs` 最短帧间隔。候选弹窗本身不能抢占编辑器焦点，输入通过 IPC 送达，因此仅对该弹窗关闭非激活限帧（`inactive_frame_interval: None`），同时保留系统本身的节能与温控策略。
2. **7 ms 突发更新合并**：不限速狂按时，连续调整窗口尺寸会挤占绘制机会。当相邻 `Show` 间隔短于 `7 ms` 时，在后台等待剩余时间并合并为最新状态；正常 60 Hz 更新间隔约 `16.67 ms` 不会触发等待，空闲时无任何常驻定时器。
3. **点击回调序号解耦**：只有候选内容、高亮项、位置、主题或可见性变化时才触发重绘；仅请求序号变化时直接更新共享序号，避免无意义的重绘。

**如何在本机复测：**
先准备好项目的 Rime 运行文件，确保没有其他轻羽服务占用会话，从仓库根目录执行（需 Cargo 与 Python 3，数据输出到独立的 `.cache/candidate-日期-时间` 目录）：

```powershell
# 快速对比：每档 5 秒，3 轮
.\scripts\stress-candidate.ps1 -Seconds 5 -Rounds 3

# 完整长测：每档 30 秒 × 3 轮 + 120 次/秒持续 15 分钟 + 静止/隐藏各 60 秒 + 压测
.\scripts\stress-candidate.ps1 -Soak -Stress

# 只测 60 和 120 档
.\scripts\stress-candidate.ps1 -Seconds 30 -Rounds 3 -Rates '60,120'
```

**测试口径说明：**
- 上述 FPS 统计的是服务端进入绘制的不同更新数，不直接等同于显示器最终扫描输出帧率；因突发更新会被合并，阅读数据时应同时看绘制覆盖率与帧间隔 P95。
- 桌面高亮可见延迟仅测固定布局下的高亮切换（含采样等待），未涵盖物理键盘硬件延迟、TSF、窗口改尺寸或显示器扫描延迟；多显示器跨 DPI 场景仍有待更多实机验证。

</details>

---

### 2. 输入引擎延迟对比（对比官方未修改 `librime 1.18.0`）

测试环境：Windows x64（Intel Core i5-11400H @ 2.70 GHz）、隔离 `SUYAN_HOME`、每页 8 候选、关闭学习与模糊音，直接对最终打包产物 `build/verify.exe` + `build/rime.dll` 测量：

| 测试集 | 指标 | 官方 `librime 1.18.0` 基线 | 当前打包版（含两份补丁） | 提速倍数 |
| --- | --- | ---: | ---: | ---: |
| **120 条日常与开发整句**（`3,496` 键） | P50 / P95 / P99 / Max | `0.337 / 5.609 / 9.925 / 16.527 ms` | **`0.190 / 0.495 / 0.696 / 1.990 ms`** | **1.8× / 11.3× / 14.3× / 8.3×** |
| **85 条开发术语**（`856` 键） | P50 / P95 / P99 / Max | `0.058 / 1.834 / 4.139 / 7.798 ms` | **`0.048 / 0.559 / 1.142 / 1.573 ms`** | **1.2× / 3.3× / 3.6× / 5.0×** |
| **184 条中英混输词**（`1,720` 键） | P50 / P95 / P99 / Max | `0.280 / 3.503 / 5.938 / 12.454 ms` | **`0.168 / 1.213 / 1.887 / 4.145 ms`** | **1.7× / 2.9× / 3.1× / 3.0×** |
| **180 字母极限连打**（`180` 键） | 总耗时 | `2,335.60 ms` | **`285.25 ms`** | **8.2×** |
| | 尾键尖峰（第 179 / 180 键） | `57.57 / 53.32 ms`（峰值 `104 ms`） | **`2.96 / 2.99 ms`** | **18～35×** |
| **超 `80 ms` 超时次数** | 压力集 | 存在超预算 | **`0`（距超时线有 26× 余量）** | — |

**正确性与兼容性验收（零退化）：**
- **候选命中一致**：120 条整句首选 `100/120`（未命中清单与官方版逐条一致）、85 条开发词 `85/85`、184 条混输词 `184/184` 可见并正确提交。
- **模糊音与简拼一致**：模糊音掩码 `0..7` 全组合及常见短简拼（`nh`、`zg`、`zgc`、`bjdx`、`beijdx`、`bjdaxue`、`gaq` 等）与官方版 **0 差异**。
- **ABI 兼容**：官方原版 `rime_dict_manager.exe` / `rime_deployer.exe` 可直接加载新版 `rime.dll`。

<details>
<summary><b>展开查看引擎优化原理与热路径改动（详见优化报告）</b></summary>

**之前为什么长句会突然卡一下？**
通过 `rime.pdb` 栈采样发现，90% 以上的尖峰耗时出现在「刚敲入下一个词的第一个声母」时（比如打完 `woxiangyongzhegemoxingshengcheng` 再按一个 `t`）。原版 `librime` 有两处瓶颈：
1. **`Syllabifier::BuildSyllableGraph` 全局阈值抬升**：尾部刚敲进一个裸声母时，会把整句前半段早已拼完整的音节重新拆开做大量简拼查表。
2. **`Table::Query` 堆分配开销**：原 BFS 队列每次入队/出队都会深拷贝 4 个 `std::vector`，且对空节点也反复构造临时对象和重复二分查找，占去 42%～52% 的 CPU 时间。

**两份最小、可独立回退的补丁（[patches/librime-1.18.0](patches/librime-1.18.0)）：**
- `0001-table-query-zero-alloc-dfs.patch`：空节点提前返回，将 BFS 改为复用缓冲的 3 层原地回溯 DFS，合并重复二分查找（结果 100% 比特级等价）。
- `0002-syllabifier-per-vertex-dominance.patch`：仅对长输入（`farthest > 8`）启用逐顶点支配剪枝；`<= 8` 字母短输入完全保留原逻辑。
- 如想换回未打补丁的官方预编译 `rime.dll`，构建时加 `-OfficialRime` 参数即可一键切回。

**同时完成的 Rust / C / TSF / Broker 热路径精简：**
- **超时与会话一致**：`Action::Focus` 独立超时预算（`500 ms / 600 ms`），修复客户端超时重置漏发 `Blur` 导致的孤儿会话与候选框残留；Broker 增加每 30 秒周期维护。
- **去掉重复计算和重绘**：第 0 页直接复用 `RimeContext.menu`；同页上下移动高亮零引擎查询、零文字重新测量、零 `SetWindowPos`；模糊音 `exact_rank` 改为增量同步；TSF 在组合串未变时跳过宿主重写。

完整采样数据和构建校验值见 [docs/performance-optimization-0.1.6.md](docs/performance-optimization-0.1.6.md)。

</details>

### 3. Emoji 面板的低开销设计

- **不影响普通打字**：日常中英文输入只在状态机里多做一次布尔判断，不碰 Rime 词库，不拖慢启动。
- **按需建索引**：全量表情目录与拼音别名索引在第一次按下 `:` 时才构建（耗时 `< 5 ms`），此前不占内存。
- **不增加 IPC 负担**：TSF 与后台服务之间的 Named Pipe 只传一个轻量布尔标记，完整表情网格直接在后台进程内渲染，复用同一个无焦点候选弹窗。

---

## 界面与功能

### 1. 候选框与 Emoji 快捷面板

- **候选框**：无焦点跟随光标弹出，同步浅色/深色主题，支持键盘和鼠标直接点选。
- **Emoji 快捷面板**：
  - **触发与防误触**：中文模式下、未在拼词时输入 `:` 弹出面板；想打冒号时连按 `::` 直接上屏；跟在数字后面（如 `12:30`）自动放行，不会误弹。
  - **浏览与搜索**：固定 `8×5`（单页 40 个）彩色网格，顶部 10 个分类（常用 / 表情 / 人物 / 自然 / 食物 / 旅行 / 活动 / 物品 / 符号 / 旗帜）；支持直接打英文短码（如 `:smile`、`:+1`、`:100`）或拼音（如 `:xiao`、`:zan`、`:huo`）过滤。
  - **选词与常用记忆**：按 `Space` 上屏高亮表情、按 `1-9` 快选前 9 项、打闭合冒号（如 `:smile:`）精确命中即直接上屏；支持鼠标点击、滚轮或 `PgUp`/`PgDn` 翻页、`Tab`/`Shift+Tab` 切分类；用过的表情自动记入本机「常用」（最多保留 32 个）。不需要的话可在设置里一键关闭。

### 2. 设置中心

独立进程、基于 Rust + WebView2（[tao](https://github.com/tauri-apps/tao) / [wry](https://github.com/tauri-apps/wry)）构建的四分页双栏设置窗口（单文件约 `2.25 MB`，前端资源编译期静态嵌入），与常驻的 GPUI 候选框核心彻底隔离、零影响打字性能；支持定制无边框圆角标题栏、窗口缩放、高 DPI 与系统浅/深色自适应、流畅弹簧微动效，并在关闭窗口时自动回收全部关联 WebView2 子进程（零常驻后台、零残留内存）：

<div align="center">

<img src="docs/preview-gallery.png" width="880" alt="轻羽输入法模糊音配置与词库管理页面">

<sub>左侧：带总开关与读音示例的「模糊音」页面 · 右侧：支持拖放导入与按文件管理的「词库管理」页面</sub>

</div>

<br>

| 页面 / 入口 | 具体功能 |
| --- | --- |
| **输入设置** | • **输入习惯**：按应用记住中英文、中文标点、**Emoji 快捷面板开关**、**记住常用 Emoji 与一键清空记录**、模糊音状态快捷入口<br>• **用词习惯**：本地词频学习开关（点 `?` 可直接查看、复制路径或打开 `rime_ice.userdb` 所在文件夹）、内嵌式**自定义短语表格编辑器**（带条数统计、实时与重复简码双向高亮校验，保存保留原注释）<br>• 底部提供「重新加载」和「恢复默认设置」（恢复默认会保留已导入词库和自定义短语） |
| **模糊音** | • 独立总开关：关闭后记住原有勾选，下次打开直接恢复<br>• **平翘舌**（`z↔zh c↔ch s↔sh`）、**前后鼻音**（`an↔ang en↔eng in↔ing`）、**鼻音和边音**（`n↔l`）分项开关与例词，准确读音始终排在前面 |
| **候选外观** | • 每页 **5～9 个**候选、**14～22 px** 字号、**跟随系统 / 浅色 / 深色**三种配色<br>• 下方实时显示候选栏预览效果，调完立刻生效 |
| **词库管理** | • 拖放或批量选择 UTF-8 `.txt` / `.tsv` 文件（单文件最大 16 MB）；纯词表自动生成拼音，多音字支持 `词条 + Tab + 拼音` 和 Rime 导出格式<br>• 按导入文件单独记录在用户目录 `imports/`，可看导入条数/跳过行数/日期、单独删除（不影响原文件和其他词库）<br>• 一键**导出学习记录**（Rime 格式）或**导出合并词库**（跨来源去重） |
| **侧栏底部** | • 显示当前版本号并提供**「检查更新」**按钮 |

### 3. 试打窗口与任务栏图标

- **轻羽输入法试打**：开始菜单内置的独立练习窗口，可以直接测试拼音、开发词和 `:` Emoji 面板；它使用隔离目录运行，不会污染日常个人词频，适合排查某款软件是否兼容。

<details>
<summary><b>查看任务栏与语言栏输入模式图标（浅色 / 深色主题）</b></summary>

<div align="center">
  <br>
  <img src="docs/icons-0.1.2.png" width="480" alt="浅色与深色主题下的任务栏输入模式图标">
  <br>
  <sub>浅色 / 深色系统主题下的模式图标（羽毛品牌图标 · 中 · A）</sub>
</div>

</details>

---

## 安装、更新与源码构建

### 方式一：直接安装（推荐）

前往 [GitHub Releases](https://github.com/lss1314dks/Plume-IME/releases/latest) 下载最新的 `Plume-IME-Setup.exe`，右键以管理员身份运行安装。

- **不删系统微软拼音、无需重启**：装好后按 **`Win + 空格`** 切到 **轻羽输入法**，在记事本输入 `nihao` 按空格即可使用。
- **开始菜单自带工具**：安装后会生成 **轻羽输入法设置** 和 **轻羽输入法试打** 两个入口。

### 应用内检查更新与旧版升级

- **`v0.1.10` 及以后版本**：打开「轻羽输入法设置」，点击左下角 **「检查更新」**。只有主动点击时才会连接 GitHub Releases；确认更新后自动下载安装包并校验 **SHA-256**，随后关闭设置窗口启动安装向导，并在安装完成后自动重启输入法服务。已经打开的程序可能还在用旧版输入模块，重新打开该程序即可生效。
- **旧版原地升级**：`v0.1.10` 以前版本，以及更名前装过 **lyshen拼音** 的用户，首次直接下载新版安装包覆盖安装即可，原有设置、自定义短语与个人词库都会保留。

### 方式二：从源码本地构建

前置环境：Windows 10/11 x64、PowerShell 7、Git、Rustup、Visual Studio C++ 桌面开发工具（含 x64/x86 MSVC、CMake、Ninja、Windows SDK），完整说明见 [CONTRIBUTING.md](CONTRIBUTING.md)。

```powershell
git clone https://github.com/lss1314dks/Plume-IME.git
cd Plume-IME
rustup target add i686-pc-windows-msvc

# 完整构建（应用 librime 性能补丁 + 编译词库 + 打包 x64/x86 安装包）
.\scripts\build.ps1

# 只改了 Rust 代码时跳过词库编译
.\scripts\build.ps1 -SkipData

# 改用上游未修改的官方预编译 rime.dll
.\scripts\build.ps1 -OfficialRime

# 运行安装程序
.\dist\Plume-IME-Setup.exe
```

---

## 常用按键速查

| 按键 / 操作 | 作用 | 示例 |
| --- | --- | --- |
| **全拼 / 简拼 / 整句** | 连续输入拼音，支持全简混输与长句 | `nihao` / `nh` → 你好，`beijdx` → 北京大学 |
| **开发术语与混输** | 空格或数字上屏格式化词条，回车保留原始字母 | `gitfenzhi` → **Git分支**，`cargotest` → **cargo test**，`mcpfuwuqi` → **MCP服务器** |
| **`:`（中文模式）** | 打开 Emoji 快捷面板；支持英文短码与拼音搜索 | `:smile` / `:xiao` 检索，`:smile:` 直接上屏，`1-9`/空格选词，`Tab` 切分类，`::` 打出冒号 |
| **单按 `Shift`** | 切换中 / 英文（默认按应用记住） | 写代码保持英文，聊微信保持中文 |
| **`Space` / `1-9` / 小键盘** | 上屏高亮候选 / 按编号选词 | 无候选时小键盘输数字，有候选时按编号选词 |
| **`Enter` / `Esc`** | 上屏原始字母 / 取消当前输入 | 终端里敲英文命令直接回车不打断 |
| **`↑` `↓` / `-` `=` / `PgUp` `PgDn`** | 同页移动高亮 / 翻页 | 同页移动不重算引擎、不重绘多余内容 |
| **`Ctrl + .` / `Shift + Space`** | 切换中英文标点 / 全半角 | `3.14`、`12:30` 自动保持半角小数点与冒号 |

> 更多设置细则、自定义短语写法、词库文件格式以及微软拼音个人词表迁移（`python scripts/import_microsoft.py --check --apply`），请看 [使用指南](docs/guide.md)。

---

## 系统架构与源码目录

<div align="center">

<img src="docs/architecture.svg" width="880" alt="轻羽输入法 (Plume IME) 系统架构图：宿主应用、Windows TSF、Named Pipe IPC、独立后台服务与本地离线数据层">

</div>

| 目录 / 文件 | 负责内容 |
| --- | --- |
| [`platforms/tsf/`](platforms/tsf/src) | Windows 32/64 位 TSF 组件：拦截按键、内联组合串、光标位置锚定、语言栏图标 |
| [`crates/core/`](crates/core/src) | 共享 IPC 协议、分级超时预算、服务端进程校验、配置与导入词库存储（`dictionaries.rs`）、候选框压测客户端（`candidate-bench.rs`） |
| [`crates/engine/`](crates/engine/src) | 输入会话状态机、C 适配层、自定义短语与导入词库整合、Emoji 索引与检索（`emoji.rs` / `emoji_aliases.rs`）、引擎基准工具（`verify.rs`） |
| [`crates/settings/`](crates/settings/src) | 独立轻量设置中心 `suyan-settings`（`tao` / `wry` WebView2 桌面壳体、内嵌前后端 UI 与 IPC、词库管理、内嵌自定义短语表格编辑器、关窗 Job Object 子进程回收） |
| [`apps/`](apps/src) | `suyan-server`（Broker + GPUI 候选/Emoji 弹窗 + `perf.rs` 采样）、`suyan-playground`（试打窗口） |
| [`patches/librime-1.18.0/`](patches/librime-1.18.0) | 两份独立、可回退的 `librime 1.18.0` 性能补丁 |
| [`resources/`](resources) | Rime 输入方案、开发词表、混输词表、羽毛图标 SVG/ICO 与第三方许可文件 |
| [`scripts/`](scripts) | 依赖检查、`librime` 补丁构建、词库编译、整句对比、候选框压测（`stress-candidate.ps1`）、检查更新（`update.ps1`）、微软词表迁移与一键打包 |
| [`installer/Suyan.iss`](installer/Suyan.iss) | Inno Setup 打包脚本（支持无重启替换 TSF DLL 与旧版无损迁移） |

---

## 相关文档、反馈与致谢

- **文档与测试报告**：[使用指南](docs/guide.md) · [候选框第一阶段性能验证](docs/performance-candidate-phase1.md) · [引擎性能优化报告](docs/performance-optimization-0.1.6.md) · [基础功能验收记录](docs/input-verification-0.1.5.md) · [更新记录](CHANGELOG.md)
- **问题反馈**：前往 [GitHub Issues](https://github.com/lss1314dks/Plume-IME/issues) 提交，尽量写明目标程序版本、按键顺序和预期结果；请勿附带私人内容，隐私说明见 [SECURITY.md](SECURITY.md)。
- **开源致谢**：输入引擎基于 [librime 1.18.0](https://github.com/rime/librime)，主词库来自 [雾凇拼音 (rime-ice)](https://github.com/iDvel/rime-ice)，补充词条精选自 [万象拼音](https://github.com/amzxyz/rime-wanxiang) 与 [袖珍简化字拼音](https://github.com/rime/rime-pinyin-simp)，界面、系统接入与基础库使用 [GPUI](https://github.com/zed-industries/zed)、[wry](https://github.com/tauri-apps/wry)、[tao](https://github.com/tauri-apps/tao)、[windows-rs](https://github.com/microsoft/windows-rs)、[pinyin](https://crates.io/crates/pinyin) 与 [emojis](https://crates.io/crates/emojis)。完整署名与许可见 [NOTICE.md](NOTICE.md)。
- **许可说明**：本仓库原创代码暂未指定开源许可证；引用的第三方组件与词库各自适用其原有许可。
