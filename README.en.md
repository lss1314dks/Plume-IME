<div align="center">

<img src="resources/icons/suyan.svg" width="64" alt="Plume IME icon">

# Plume IME · 轻羽输入法

**A local Simplified Chinese Pinyin IME for Windows: ad-free, fast, and smooth on high-refresh displays — built for everyday writing and coding**

[![Version](https://img.shields.io/github/v/release/lss1314dks/Plume-IME?color=0067C0&style=flat-square)](https://github.com/lss1314dks/Plume-IME/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20(x64%20%26%20x86)-0078D6?style=flat-square)](CONTRIBUTING.md)
[![Stack](https://img.shields.io/badge/built%20with-Rust%20%2B%20GPUI%20%2B%20WebView2%20%2B%20TSF-EA580C?style=flat-square)](Cargo.toml)
[![Engine](https://img.shields.io/badge/engine-librime%201.18.0%20(Patched)-16A34A?style=flat-square)](patches/librime-1.18.0)
[![Privacy](https://img.shields.io/badge/typing-offline-0F766E?style=flat-square)](SECURITY.md)

[简体中文](README.md) · English · [Highlights](#key-highlights) · [Benchmarks](#benchmarks) · [Interface & Features](#interface--features) · [Install & Update](#install-update--build) · [Shortcuts](#everyday-shortcuts) · [Architecture](#architecture--source-map) · [Changelog](CHANGELOG.md)

<br>

<img src="docs/preview-ui.png" width="880" alt="Plume IME Settings Center: Light Input Settings on the left and Dark Candidate Appearance with live preview on the right">

<sub>Lightweight Settings Center: Light Input Settings (left) and Dark Candidate Appearance with live preview (right); the candidate popup & Emoji picker remain on native 120 FPS GPUI</sub>

</div>

---

## Key Highlights

Many desktop IMEs get in the way with floating toolbars, ad popups, awkward English/Chinese switching between IDEs and chat apps, or sudden pauses on long sentences. **Plume IME (轻羽输入法)** focuses on getting daily Chinese typing right:

| Highlight | Details |
| --- | --- |
| **Clean and quiet** | No floating toolbar, no ad popups, no telemetry; unfinished Pinyin stays inline at your caret while the popup shows only candidates |
| **Offline typing, opt-in updates** | Typing, frequency learning, and recent emoji history all stay on your machine; network access happens only when you click **Check for Updates (`检查更新`)** to query GitHub Releases and verify SHA-256 |
| **120 FPS UI & sub-millisecond engine** | The candidate popup sustains **120 FPS** on high-refresh monitors (`119.97 FPS` over 15 minutes), while the patched engine keeps long-sentence P95 latency at **`0.495 ms`** with zero timeouts |
| **Smooth mixed-language coding** | Tap `Shift` to switch Chinese/English with per-app memory (English in your IDE, Chinese in chat); includes 85 developer terms + 184 mixed-language entries, `Enter` keeps raw ASCII, and `3.14` / `12:30` keep half-width punctuation automatically |
| **Built-in Emoji quick picker** | Type `:` in Chinese mode to open an emoji grid with English shortcode (`:smile`) and Pinyin (`:xiao`) search, categories, and recent history; type `::` for a literal colon |
| **Full control over dictionaries & phrases** | Drag-and-drop UTF-8 `.txt`/`.tsv` dictionaries (up to 16 MB/file, auto-Pinyin for plain word lists), manage or delete per source, edit custom phrases, export learned or merged dictionaries, and migrate personal entries from Microsoft Pinyin |

---

## Benchmarks

A responsive IME needs two things: **fast lookup** (computing candidates as soon as a key is pressed) and **smooth rendering** (keeping the candidate popup up to date without dropping frames on high-refresh displays). Below are the measured numbers for both, along with commands to reproduce them locally.

### 1. Candidate Popup Refresh & Long-Run Stability (Windows · 120 Hz · Release)

<p align="center">
  <a href="docs/performance-candidate-phase1.md"><img src="docs/plume-performance.svg" width="880" alt="Plume IME candidate popup benchmark: 120 updates/sec sustained for 15 minutes at 119.97 FPS average, 99.97% draw coverage, 0.598 ms P95 key IPC latency, and 12.58 ms P95 highlight visibility latency"></a>
</p>

<p align="center">
  <a href="docs/performance-candidate-phase1.md">Full benchmark report & instructions (ZH)</a> · <a href="docs/plume-performance.png">Download PNG</a>
</p>

#### Short-Run Load Comparison

Measured on the same machine with the same input sequence (cycling `ni` / `nih` / `niha` / `nihao` and backspaces while checking the top candidate), 5 seconds per rate, median of 3 rounds. Before optimization, GPUI capped inactive windows at 30 Hz — and because an IME popup must stay inactive so it does not steal editor focus, it hit that 30 Hz ceiling. Lifting the inactive cap on the popup and coalescing bursts yields:

| Update Rate | Before (Draw FPS) | After (Draw FPS) | Before (Coverage) | After (Coverage) | Before (Frame Gap P95) | After (Frame Gap P95) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| **60 / sec** | `30.20 FPS` | **`60.00 FPS`** | `50.33%` | **`100%`** | `34.36 ms` | **`17.52 ms`** |
| **120 / sec** | `30.20 FPS` | **`119.99 FPS`** | `25.17%` | **`100%`** | `35.24 ms` | **`9.33 ms`** |
| **240 / sec** | `30.20 FPS` | **`102.00 FPS`** | `12.58%` | **`42.50%`** | `37.19 ms` | **`15.22 ms`** |
| **Unthrottled** | `17.60 FPS` | **`98.98 FPS`** | `1.65%` | **`8.66%`** | `125.16 ms` | **`22.16 ms`** |

> Across the 3 short-run rounds, average server CPU usage dropped from `0.371` to `0.308` logical cores, with a peak working set of `66.26 MiB`.

#### Soak Test, Pixel-Level Highlight Latency & Resource Stability

| Test | Setup | Measured Result |
| --- | --- | --- |
| **60 / sec multi-round** | 30 seconds × 3 rounds | `1,798 / 1,800 / 1,800` draws (**99.96%** coverage); median frame gap `16.649–16.661 ms`, P95 `17.425–17.612 ms`, P99 `17.899–18.200 ms`, zero gaps over `50 ms` |
| **120 / sec soak test** | **15 minutes** continuous (`108,000` updates) | **`107,973` draws** (**99.97%** coverage), **`119.97 FPS`** average; frame gap P95 **`9.104 ms`**, P99 `9.521 ms` |
| **Key IPC round-trip** | **`100,008`** consecutive key requests | Median `0.380 ms` · P95 **`0.598 ms`** · P99 `0.721 ms` · Max `5.198 ms` |
| **Desktop highlight latency** | Isolated copy; alternating Up/Down highlight sampled on screen via `GetPixel` | 10 / sec (`60/60`): median `10.063 ms` / P95 `13.006 ms`<br>60 / sec (`600/600`): median `9.883 ms` / P95 **`12.576 ms`** / Max `13.082 ms` |
| **Memory & handles** | ~**31 minutes** continuous sampling | Peak working set **`66.86 MiB`**, peak private bytes `83.80 MiB`; ended at `484` handles, `39` GDI objects, `3` USER objects |
| **Idle & show/hide stability** | 60 s static + 60 s hidden + visibility checks | Zero extra redraws while static or hidden; **10,000** show/hide cycles passed without stealing focus |

<details>
<summary><b>How the candidate popup was optimized, measurement scope & local reproduction</b></summary>

**Three changes made the difference:**
1. **Lift the 30 Hz inactive window cap**: GPUI defaults to a `33,333 µs` minimum frame interval for inactive windows. Since the candidate popup never takes focus and receives updates over IPC, `inactive_frame_interval: None` is enabled on this popup only while respecting OS power/thermal policies.
2. **7 ms burst coalescing**: Under unthrottled bursts, back-to-back window resizes can starve paint messages. When consecutive `Show` events arrive within `7 ms`, a single background wait coalesces them into the latest state. Normal 60 Hz updates (~`16.67 ms`) never wait, and idle state runs zero timers.
3. **Decoupled click-handler serials**: Redraws happen only when candidates, selection, anchor, theme, or visibility change. Serial-only updates mutate the shared token in place without repainting.

**Reproduce locally:**
Prepare the Rime runtime files, ensure no other Plume IME server holds the session mutex, and run from the repository root (requires Cargo and Python 3; outputs go to an isolated `.cache/candidate-YYYYMMDD-HHMMSS` folder):

```powershell
# Quick comparison: 5 seconds per rate, 3 rounds
.\scripts\stress-candidate.ps1 -Seconds 5 -Rounds 3

# Full soak & stress: 30s × 3 rounds + 15 min at 120/s + 60s static/hidden + probe stress
.\scripts\stress-candidate.ps1 -Soak -Stress

# Test only 60 and 120/s
.\scripts\stress-candidate.ps1 -Seconds 30 -Rounds 3 -Rates '60,120'
```

**Measurement scope & caveats:**
- Reported FPS counts distinct candidate updates entering `Popup::render`, not final monitor scan-out FPS. Because burst updates are coalesced, always read FPS alongside coverage and P95 frame gap.
- Desktop highlight latency measures fixed-layout selection changes (including polling wait) and excludes physical keyboard latency, TSF overhead, window resizing, and display scan-out. Multi-monitor mixed-DPI setups still need broader real-world testing.

</details>

---

### 2. Engine Latency vs. Unmodified `librime 1.18.0`

Measured on Windows x64 (Intel Core i5-11400H @ 2.70 GHz), isolated `SUYAN_HOME`, 8 candidates per page, learning and fuzzy Pinyin off, running the final packaged `build/verify.exe` + `build/rime.dll`:

| Corpus | Metrics | Official `librime 1.18.0` | Packaged Build (Patched) | Speedup |
| --- | --- | ---: | ---: | ---: |
| **120 Sentences** (`3,496` keys) | P50 / P95 / P99 / Max | `0.337 / 5.609 / 9.925 / 16.527 ms` | **`0.190 / 0.495 / 0.696 / 1.990 ms`** | **1.8× / 11.3× / 14.3× / 8.3×** |
| **85 Developer Terms** (`856` keys) | P50 / P95 / P99 / Max | `0.058 / 1.834 / 4.139 / 7.798 ms` | **`0.048 / 0.559 / 1.142 / 1.573 ms`** | **1.2× / 3.3× / 3.6× / 5.0×** |
| **184 Mixed-Language Terms** (`1,720` keys) | P50 / P95 / P99 / Max | `0.280 / 3.503 / 5.938 / 12.454 ms` | **`0.168 / 1.213 / 1.887 / 4.145 ms`** | **1.7× / 2.9× / 3.1× / 3.0×** |
| **180-Char Stress Test** (`180` keys) | Total time | `2,335.60 ms` | **`285.25 ms`** | **8.2×** |
| | Tail spike (keys 179 / 180) | `57.57 / 53.32 ms` (peak `104 ms`) | **`2.96 / 2.99 ms`** | **18–35×** |
| **Over-`80 ms` Timeouts** | Stress corpus | Present | **`0` (26× headroom)** | — |

**Correctness & compatibility (zero regressions):**
- **Exact candidate parity**: 120 sentences top-1 `100/120` (identical miss list to upstream), 85 developer terms `85/85`, 184 mixed-language terms `184/184` visible and committed accurately.
- **Fuzzy Pinyin & abbreviations**: **0 differences** across all fuzzy bitmasks (`0..7`) and common short abbreviations (`nh`, `zg`, `zgc`, `bjdx`, `beijdx`, `bjdaxue`, `gaq`).
- **ABI compatible**: Unmodified `rime_dict_manager.exe` and `rime_deployer.exe` load the patched `rime.dll` directly.

<details>
<summary><b>Why long sentences stalled & what the patches changed (full report in ZH)</b></summary>

**Root causes identified via `rime.pdb` stack sampling:**
Over 90% of latency spikes occurred right when typing the first initial of the next word in a long sentence (e.g. typing `t` right after `woxiangyongzhegemoxingshengcheng`):
1. **Global threshold expansion in `Syllabifier::BuildSyllableGraph`**: A single bare trailing initial raised the global pruning threshold across the entire sentence, causing already-complete prefixes to expand into dozens of abbreviation edges.
2. **Heap-allocation storm in `Table::Query`**: The original BFS queue deep-copied four `std::vector`s per node, allocated temporary objects on empty entries, and repeated binary searches — consuming 42%–52% of CPU time.

**Two minimal, reversible patches ([patches/librime-1.18.0](patches/librime-1.18.0)):**
- `0001-table-query-zero-alloc-dfs.patch`: Short-circuits empty trie nodes, replaces BFS with a 3-level in-place DFS reusing a single buffer, and merges duplicate binary searches (100% bit-exact output).
- `0002-syllabifier-per-vertex-dominance.patch`: Applies per-vertex dominance pruning only for long inputs (`farthest > 8`), leaving short inputs (`<= 8` chars) completely untouched.
- To package upstream unmodified `rime.dll` instead, pass `-OfficialRime` to `.\scripts\build.ps1`.

**Rust / C / TSF / Broker hot-path cleanups:**
- Dedicated `Action::Focus` timeout budget (`500 ms / 600 ms`), `Blur` cleanup after client timeout resets to prevent orphaned sessions, and 30-second periodic broker maintenance.
- Page-0 `RimeContext.menu` reuse, zero-query / zero-relayout / zero-`SetWindowPos` same-page `Up`/`Down` moves, incremental fuzzy `exact_rank` sync, and skipping unchanged TSF text rewrites.

Full stack sampling data and SHA-256 build checksums (in Chinese): [docs/performance-optimization-0.1.6.md](docs/performance-optimization-0.1.6.md).

</details>

### 3. Zero-Overhead Emoji Picker Design

- **No impact on regular typing**: Normal Chinese/English typing adds only a single boolean check in the session state machine and never touches Rime dictionaries or startup latency.
- **Lazy indexing**: The full emoji catalog and Pinyin alias index build on the first `:` press (`< 5 ms`).
- **No extra IPC payload**: Only a lightweight boolean flag crosses the Named Pipe; the `8×5` emoji grid is passed in-process inside `suyan-server` and reuses the same non-activating popup window.

---

## Interface & Features

### 1. Candidate Popup & Emoji Quick Picker

- **Candidate Popup**: Follows your caret without taking focus, adapts to Light/Dark themes, and supports both keyboard and mouse selection.
- **Emoji Quick Picker**:
  - **Trigger & anti-misfire**: Press `:` while idle in Chinese mode to open the picker; press `::` to insert a literal colon immediately; colons after digits (e.g. `12:30`) pass straight through as ASCII `:`.
  - **Browse & search**: Fixed `8×5` (40 items/page) color emoji grid with 10 category tabs (Recent + 9 Unicode groups). Search directly with English shortcodes (`:smile`, `:+1`, `:100`) or Pinyin keywords (`:xiao`, `:zan`, `:huo`).
  - **Pick & history**: Press `Space` for the highlighted emoji, `1-9` for the top 9 matches, or close the colon (`:smile:`) to commit an exact match immediately. Supports mouse click, scroll wheel / `PgUp` / `PgDn` paging, and `Tab` / `Shift+Tab` category switching. Recently used emoji are saved locally (up to 32 items). Can be disabled anytime in Settings.

### 2. Settings Center

A standalone four-tab Settings app built with Rust + WebView2 ([tao](https://github.com/tauri-apps/tao) / [wry](https://github.com/tauri-apps/wry), ~`2.25 MB` single binary with statically embedded assets), fully isolated from the resident GPUI candidate popup so typing performance is untouched. Features a custom frameless titlebar, resizable layout, HiDPI & System/Light/Dark themes, smooth spring transitions, and automatic Windows Job Object teardown that terminates all associated WebView2 child processes the moment you close the window:

<div align="center">

<img src="docs/preview-gallery.png" width="880" alt="Plume IME Fuzzy Pinyin and Dictionary Management tabs">

<sub>Left: Fuzzy Pinyin with master toggle and examples · Right: Drag-and-drop multi-source Dictionary Manager</sub>

</div>

<br>

| Tab / Area | Capabilities |
| --- | --- |
| **Input Settings (`输入设置`)** | • **Input habits**: per-app Chinese/English memory, Chinese punctuation toggle, **Emoji Quick Picker toggle**, **Emoji history toggle & one-click clear**, quick link to Fuzzy Pinyin<br>• **Vocabulary habits**: local frequency learning toggle (click `?` to view, copy, or open the `rime_ice.userdb` folder), embedded **Custom Phrase Table Editor** with entry count, live duplicate-shortcut highlighting, and comment preservation<br>• Bottom **Reload** and **Reset to Defaults** buttons (reset keeps imported dictionaries and custom phrases) |
| **Fuzzy Pinyin (`模糊音`)** | • **Master toggle**: preserves selected groups when turned off and restores them when re-enabled<br>• Separate toggles for **retroflex** (`z↔zh c↔ch s↔sh`), **nasals** (`an↔ang en↔eng in↔ing`), and **n/l** (`n↔l`) with examples; exact matches always rank first |
| **Appearance (`候选外观`)** | • **5–9** candidates per page, **14–22 px** font size, **System / Light / Dark** themes<br>• Live candidate bar preview underneath that updates immediately |
| **Dictionaries (`词库管理`)** | • Drag-and-drop or batch-select UTF-8 `.txt` / `.tsv` files (up to 16 MB each); plain word lists auto-generate Pinyin, and polyphones support `word<Tab>pinyin` or Rime export format<br>• Stored independently per source under `imports/` with entry count, skipped lines, date, and safe deletion (original files and other dictionaries stay untouched)<br>• One-click **Export Learned Vocabulary** (Rime format) or **Export Merged Dictionaries** (deduplicated) |
| **Sidebar footer** | • Displays current version and **Check for Updates (`检查更新`)** |

### 3. Practice Window & Taskbar Indicators

- **Plume IME Practice (`轻羽输入法试打`)**: Standalone practice window in the Start menu supporting Pinyin, developer terms, and the `:` Emoji picker. It runs in an isolated directory so testing never pollutes your personal vocabulary.

<details>
<summary><b>View taskbar & language bar mode icons (Light / Dark Windows themes)</b></summary>

<div align="center">
  <br>
  <img src="docs/icons-0.1.2.png" width="480" alt="Light and dark mode taskbar icons">
  <br>
  <sub>Taskbar & language bar indicators across light and dark Windows themes (feather icon · 中 · A)</sub>
</div>

</details>

---

## Install, Update & Build

### Option 1: Direct Install (Recommended)

Download the latest `Plume-IME-Setup.exe` from [GitHub Releases](https://github.com/lss1314dks/Plume-IME/releases/latest) and run it as Administrator.

- **Keeps Microsoft Pinyin, no reboot required**: press **`Win + Space`** to switch to **轻羽输入法**, open Notepad, type `nihao`, and press `Space`.
- **Start menu shortcuts**: installs both **轻羽输入法设置** (Settings) and **轻羽输入法试打** (Practice).

### In-App Update Check & Upgrading Older Versions

- **`v0.1.10` and later**: open Settings and click **检查更新** in the bottom-left corner. Plume IME contacts GitHub Releases only when you click it. After confirmation, it downloads the stable installer, verifies **SHA-256**, closes Settings, runs Setup, and restarts the IME service automatically. Already-open apps may keep the previous input module loaded until you reopen them.
- **Upgrading from older builds**: users on versions before `v0.1.10` or the previous name **lyshen拼音** can simply run the new installer over the existing install — settings, custom phrases, and personal dictionaries are preserved.

### Option 2: Build from Source

Prerequisites: Windows 10/11 x64, PowerShell 7, Git, Rustup, Visual Studio C++ desktop tools (x64/x86 MSVC, CMake, Ninja, Windows SDK). See [CONTRIBUTING.md](CONTRIBUTING.md).

```powershell
git clone https://github.com/lss1314dks/Plume-IME.git
cd Plume-IME
rustup target add i686-pc-windows-msvc

# Full build (patched librime 1.18.0 + dictionaries + x64/x86 installer)
.\scripts\build.ps1

# Rust-only rebuild reusing compiled dictionaries
.\scripts\build.ps1 -SkipData

# Package upstream unmodified prebuilt rime.dll instead
.\scripts\build.ps1 -OfficialRime

# Run installer
.\dist\Plume-IME-Setup.exe
```

---

## Everyday Shortcuts

| Key / Input | Behavior | Examples |
| --- | --- | --- |
| **Full / Initial / Sentence** | Continuous Pinyin with mixed full & initial input | `nihao` / `nh` → 你好, `beijdx` → 北京大学 |
| **Developer & Mixed Terms** | `Space` / digit commits formatted term; `Enter` keeps raw ASCII | `gitfenzhi` → **Git分支**, `cargotest` → **cargo test**, `mcpfuwuqi` → **MCP服务器** |
| **`:` (in Chinese mode)** | Opens Emoji Quick Picker with shortcode & Pinyin search | `:smile` / `:xiao` to filter, `:smile:` to commit directly, `1-9`/`Space` to pick, `Tab` for categories, `::` for literal colon |
| **Tap `Shift`** | Switch Chinese / English (remembered per app) | English in IDE, Chinese in chat |
| **`Space` / `1-9` / Numpad** | Commit highlighted candidate / pick by number | Numpad enters digits when idle, picks candidates while composing |
| **`Enter` / `Esc`** | Commit raw ASCII / cancel composition | Run commands in terminals without interruption |
| **`↑` `↓` / `-` `=` / `PgUp` `PgDn`** | Move highlight / turn pages | Zero engine re-query & zero unnecessary redraws on same-page moves |
| **`Ctrl + .` / `Shift + Space`** | Toggle Chinese punctuation / full-width | Keeps ASCII `.` and `:` in `3.14` and `12:30` |

> See the [User Guide](docs/guide.md) for detailed settings, custom phrase syntax, dictionary formats, and Microsoft Pinyin personal vocabulary migration (`python scripts/import_microsoft.py --check --apply`).

---

## Architecture & Source Map

<div align="center">

<img src="docs/architecture-en.svg" width="880" alt="Plume IME system architecture: Host Process, Windows TSF, Named Pipe IPC, isolated Rust + GPUI service, patched librime 1.18.0, and local offline storage">

</div>

| Path | Responsibility |
| --- | --- |
| [`platforms/tsf/`](platforms/tsf/src) | Windows x64/x86 TSF component: key handling, inline composition, caret anchoring, language bar icons |
| [`crates/core/`](crates/core/src) | Shared IPC protocol, tiered timeouts, peer process verification, settings, imported dictionary store (`dictionaries.rs`), candidate benchmark client (`candidate-bench.rs`) |
| [`crates/engine/`](crates/engine/src) | Input session state machine, C adapter, custom phrase & imported dictionary integration, Emoji catalog & search (`emoji.rs` / `emoji_aliases.rs`), engine benchmark (`verify.rs`) |
| [`crates/settings/`](crates/settings/src) | Standalone lightweight Settings Center `suyan-settings` (`tao` / `wry` WebView2 shell, embedded UI & IPC, dictionary manager, inline custom phrase table editor, Job Object child-process cleanup on close) |
| [`apps/`](apps/src) | `suyan-server` (Broker + GPUI candidate/Emoji popup + `perf.rs` instrumentation), `suyan-playground` (Practice window) |
| [`patches/librime-1.18.0/`](patches/librime-1.18.0) | Two minimal, auditable, reversible `librime 1.18.0` performance patches |
| [`resources/`](resources) | Rime schemas, developer & mixed-language dicts, feather SVG/ICO icons, third-party notices |
| [`scripts/`](scripts) | Dependency checks, patched `librime` build, dictionary compilation, sentence comparison, candidate stress test (`stress-candidate.ps1`), updater (`update.ps1`), Microsoft Pinyin migration, packaging |
| [`installer/Suyan.iss`](installer/Suyan.iss) | Inno Setup script (side-by-side versioned TSF DLL updates without reboot & lossless upgrade) |

---

## Docs, Feedback & Credits

- **Docs & Reports**: [User Guide](docs/guide.md) · [Candidate Popup Phase 1 Benchmark (ZH)](docs/performance-candidate-phase1.md) · [Engine Optimization Report (ZH)](docs/performance-optimization-0.1.6.md) · [Baseline Input Verification (ZH)](docs/input-verification-0.1.5.md) · [Changelog](CHANGELOG.md)
- **Bug Reports**: Open an issue on [GitHub Issues](https://github.com/lss1314dks/Plume-IME/issues) with the target app version, keystrokes, and expected behavior. Use synthetic examples and review [SECURITY.md](SECURITY.md).
- **Credits**: Built with [librime 1.18.0](https://github.com/rime/librime), [Rime Ice](https://github.com/iDvel/rime-ice), curated entries from [Wanxiang](https://github.com/amzxyz/rime-wanxiang) and [rime-pinyin-simp](https://github.com/rime/rime-pinyin-simp), [GPUI](https://github.com/zed-industries/zed), [wry](https://github.com/tauri-apps/wry), [tao](https://github.com/tauri-apps/tao), [windows-rs](https://github.com/microsoft/windows-rs), [pinyin](https://crates.io/crates/pinyin), and [emojis](https://crates.io/crates/emojis). Full attributions are in [NOTICE.md](NOTICE.md).
- **Licensing**: No open-source license has been assigned to the original code yet; third-party components and dictionaries retain their respective licenses.
