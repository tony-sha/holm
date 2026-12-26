<div align="center">

<img src="./docs/assets/holm-icon.svg" alt="Holm 图标" width="84" height="84" />

# Holm

**小小工具，随你而变 —— 面向 macOS 与 iOS 的本地优先、AI 可塑原生应用。**

[![Release](https://img.shields.io/badge/Release-v1.0.0-15584d?style=flat-square)](https://github.com/tony-sha/holm/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/tony-sha/holm/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/tony-sha/holm/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-3B82F6?style=flat-square)](./LICENSE)
[![Platforms](https://img.shields.io/badge/Platforms-macOS%2015%2B%20%C2%B7%20iOS%2018%2B%20%C2%B7%20Android%208%2B-0EA5E9?style=flat-square)](#快速上手)
[![Website](https://img.shields.io/badge/%E5%AE%98%E7%BD%91-Holm-14B8A6?style=flat-square)](https://tony-sha.github.io/holm/zh/)
[![English](https://img.shields.io/badge/Docs-English-10B981?style=flat-square)](./README.md)

<p>
  <a href="https://tony-sha.github.io/holm/zh/">
    <img src="./site/assets/og-card.png" alt="Holm — 小小工具，随你而变。基于 SwiftUI + Rust、SQLite E2EE、离线单文件 HTML 与本地 MCP 的 macOS 与 iOS 本地优先可塑原生应用，附咖啡因雷达小岛预览。" width="880" />
  </a>
</p>

`SwiftUI + Rust · 声明式 JSON IR · SQLite E2EE · 离线单文件 HTML · 本地 MCP Server · BYOK`

[为什么选择真原生](#为什么选择真原生) · [快速上手](#快速上手) · [内置小岛与实时塑形](#内置小岛与实时塑形) · [官方网站](https://tony-sha.github.io/holm/zh/) · [本地优先隐私承诺](#本地优先隐私承诺) · [路线图](#路线图)

</div>

---

**Holm**（古诺斯语：*水中小岛*）是一款基于 **SwiftUI + Rust**、**本地优先（Local-first）**且面向 AI Agent 时代的**可塑软件（Malleable Software）**原生应用引擎。它既不强迫用户迁就僵化的 SaaS 模板，也不依靠脆弱的 WebView 拼装，而是通过冻结的声明式 **IslandSpec IR v1.0**（`ir_version: "1.0"`，永久向后兼容 `"0.5"`）+ 单一同步 Rust 内核（`holm-core`）渲染真原生个人小工具（「小岛」），原生支持 **SQLite E2EE** 增量同步、**离线单文件 HTML** 双向导入导出、零网络**本地 MCP Server**（`holm-cli`）与显式选模 **BYOK** AI 塑形。

---

## 为什么选择真原生

| 核心维度 | Holm（`Rust 内核 + 真 SwiftUI / Compose`） | Electron / WebView | React Native / Flutter | 封闭低代码 / No-Code |
| --- | --- | --- | --- | --- |
| **原生手感与系统集成** | 直接映射平台原生原语（`ViewNodeKind`），原生 HIG 交互、Apple Keychain 与系统快捷键（`⌘J` / `⌘⇧N` / `⌘⇧T`） | 浏览器内核内用 DOM/CSS 模拟原生外观 | JS 桥接或自绘 Skia/Impeller 引擎 | 受限的 Web 容器或专有播放器 |
| **Agent 实时可塑性** | 声明式 IR 在线微调与建岛，经四道确定性闸门校验与自愈，支持真实数据 Ghost 预览与 Time Machine 无损回滚 | 运行时直接改写 HTML/JS 易破坏状态一致性 | 结构级原生能力变更常需重新打包或热更受限 | 强绑定厂商预设组件与云端 Schema |
| **离线本地隐私与 BYOK** | 本地 SQLite WAL；模型请求含用户指令、相关结构和合成样本；稳定 Team 签名构建用 Keychain，ad hoc 构建用权限受限的本地文件 | 常依赖云端后端或内嵌 Chromium 存储 | 需自行搭建本地数据库与隐私隔离边界 | 数据与业务逻辑托管在厂商云端 |
| **跨平台内核复用率** | **核心逻辑 100% 沉淀在 12 个 Rust crates**（IR、公式、存储、E2EE 同步、Query、校验、Shaper 状态机、离线 HTML 编解码、CLI/MCP、评测引擎），通过 UniFFI 跨端复用 | 复用 Web 产物，但 OS 胶水层分散 | 复用 UI 层，底层存储与同步仍常各自维护 | 依赖厂商黑盒运行时 |

---

## 快速上手

**v1.0.0（MIT 协议）：** macOS 15+（Apple 芯片）已在 [GitHub 最新 Release](https://github.com/tony-sha/holm/releases/latest) 提供 ad hoc 签名 DMG（`Holm-1.0.0-macos-arm64.dmg`）并附带 Android 预览包（`Holm-1.0.0-android-preview.apk`）（未经 Developer ID 签名或公证，建议先执行 `shasum -a 256 -c SHA256SUMS.txt` 校验并阅读 Gatekeeper 说明）。仓库同时包含 macOS / iOS 18+ 多平台 Xcode 工程（`apple/Holm.xcodeproj`）与原生 Jetpack Compose Android 工程（`android/`），并已补齐 Homebrew Cask、F-Droid 元数据、iOS `PrivacyInfo.xcprivacy` 与 TestFlight 分发基建。请先阅读[安装说明](./docs/launch/INSTALL.md)或访问[双语官方网站](https://tony-sha.github.io/holm/zh/)。

### v1.0.0 封版亮点

- **`IslandSpec IR v1.0` 契约冻结（38 个原生原语）**：永久向后兼容 `"0.5"` 与 `"1.0"`，38 个顶层原语封顶，含 5 种 `PageArchetype`、正交 `node_style`、12 套主题 4 条形态学轴，正式规范见 `docs/ir-v1.0-spec.md`。
- **9 座内置小岛（6 座生活小岛 + 3 座日常追踪，中英双语）**：`生活试验台`、`交接岛`、`选择日志`、`物品余生`、`小型规则试行`、`个人说明书`，搭配经典`咖啡因雷达`、`极简日常记账`与`习惯与健身打卡`。
- **5 大岛内轻录入原语与可拖拽排序列表**：提供 `QuickActionBar`（含行内 `custom_form`）、`InlineComposer`、空态 `PromptStarter`、`NaturalDraftCard`、自动隐藏系统字段（`system: true`）的精简 `CompactForm`，以及原子持久化拖拽排序 `List`（`sortable` + `reorder_records`）。
- **BYOK 云端语音转写与动态推理档位**：内存录制 WAV 并直接调用当前活跃 AI 端点转写（支持 OpenAI 兼容 `/audio/transcriptions` 与 Gemini `inlineData`，保留端侧听写切换）；同时支持厂商动态推理档位、透明化 AI 记忆胶囊、跨岛概览与关联、外部数据导入成岛及 13 工具零网络本地 MCP / CLI。
- **18 套模板 / 36 份离线 HTML 画廊与全端无障碍**：零外链 CSP `sha256-` 离线预览，补齐 VoiceOver / macOS 全键盘可达性 / Android TalkBack 与 48dp 触控热区，全量遵守 `HolmReducedMotion` / `rememberHolmReducedMotion()`。
- **性能与 E2EE 可靠性实测达标**：Release 下 1,000 条记录查询与 6 岛今日空间聚合均低于 `12 ms`，索引计划命中索引槽，3 设备 HLC 冲突收敛与 10 张本地私有表零泄漏通过压测。

### 从源码启动 macOS 客户端（日常记录免 API Key）

> **开箱即用，无需先填 API Key：** 首次启动空库时，Holm 会自动将 **全部 9 座内置小岛**（`选择日志`、`生活试验台`、`小型规则试行`、`交接岛`、`物品余生`、`个人说明书`、`咖啡因雷达`、`极简日常记账`、`习惯与健身打卡`）装载到本地 SQLite WAL 中。**无需填写任何 API Key**，即可直接体验真原生 SwiftUI 交互、实时公式计算、搜索筛选与表单录入；仅在使用 AI Shaper 修改或创建新小岛时，才需要配置 BYOK 接口或本地 Ollama。

```bash
git clone https://github.com/tony-sha/holm.git
cd holm
# 检查完整 Xcode、Swift 6、Rust stable，并安装缺失的 Apple targets
./scripts/bootstrap-env.sh
./scripts/build-xcframework.sh
# 自动打包 build/Holm.app（若尚未构建）并直接启动
./scripts/run-macos.sh
```

`build/Holm.app` 目前为 **ad hoc 本地签名，未经 Developer ID 签名或公证**。本机构建成功不代表下载后二进制通过 Gatekeeper。首次构建需下载依赖并编译 Apple targets，不承诺固定安装耗时。

常用打包与启动参数：

```bash
# 强制重新打包并启动（支持 --debug 或 --release；默认为 release）
./scripts/run-macos.sh --rebuild --debug

# 仅打包生成 build/Holm.app 不启动
./scripts/package-macos-app.sh --release
```

启动客户端后，可在 macOS 双栏外壳（含对齐的侧边栏操作与菜单栏微视图）中体验全部 9 座内置小岛，按 `⌘K` 打开命令面板、按 `⌘J` 开关右侧 Shaper 检查器、按 `⌘⇧N` 用 AI 创建新小岛、按 `⌘⇧T` 打开 Time Machine 版本历史，并在「AI 设置」中显式选择提供方与模型（无内置默认模型；支持 OpenAI、Anthropic、Gemini、DeepSeek、OpenRouter 或本机 Ollama / LM Studio / MLX / 本机网关）。

### 源码构建与全量校验

**环境前置条件：**
- **Rust stable**：含 `rustfmt`、`clippy` 与 Apple 交叉编译目标（`aarch64-apple-darwin`、`aarch64-apple-ios`、`aarch64-apple-ios-sim`）；`rust-toolchain.toml` 跟随 stable，并未锁定数字版本
- **Xcode `16+` / Swift `6`**：支持 macOS `15.0+` 与 iOS `18.0+` SDK

```bash
# 1. 检查环境并一键补全缺失的 Rust Apple 编译目标
./scripts/bootstrap-env.sh

# 2. 编译 HolmCore.xcframework 与 UniFFI Swift 绑定
./scripts/build-xcframework.sh

# 3. 运行全量校验（加 --with-xcframework 可强制重编 XCFramework）
./scripts/check.sh
./scripts/check.sh --with-xcframework
```

`./scripts/check.sh` 会验证全部可复现指标：
- **种子一致性**：逐字节 `diff -u` 校验 `./seeds/`、`./apple/HolmKit/Sources/HolmKit/Resources/Seeds/` 与 `./android/app/src/main/assets/seeds/`（**9 座内置小岛**）
- **Rust 格式、静态检查与测试**：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo test --workspace` —— 覆盖 **12 个 crates**（含 `holm-sync`、`holm-html`、`holm-cli` 与 `holm-eval`），包含 **10 条核心确定性 Eval**（[`./evals/core_deterministic_cases.json`](./evals/core_deterministic_cases.json)）与 **20 条 Golden Eval v2**（[`./evals/golden_cases_v2.json`](./evals/golden_cases_v2.json)）；当前测试数量以命令输出为准
- **Swift 6 严格并发测试**：`swift test --package-path apple -Xswiftc -warnings-as-errors`，包含 Swift ↔ Rust ↔ SQLite 真实端到端集成测试；当前数量以命令输出为准
- **Apple 双端与 Xcode 工程校验**：`HolmMacApp`（macOS 15）、`HolmKit`（iOS 18 Simulator）、`HolmApp`（iOS 18 Simulator）Swift 6 编译/类型检查、`scripts/gen_xcodeproj.py --check` 及 `xcodebuild` 构建 `HolmMac` 与 `Holm`（iOS Simulator）

---

## 内置小岛与实时塑形

仓库在 [`./seeds/`](./seeds/) 内置了 **9 座完整的内置小岛**（6 座 `IR v1.0` 生活小岛 + 3 座经典日常追踪），端到端演示两级公式沙箱、5 大岛内录入原语、可拖拽排序列表、跨 Query 聚合与声明式动作：

| 内置小岛 | 分类 | 定义文件 | 核心能力展示 |
| --- | --- | --- | --- |
| **生活试验台 (Life Lab)** | 生活小岛 | [`seeds/life_lab.json`](./seeds/life_lab.json) | 14 天个人实验日志，`VisualPlot` 舒适带与目标虚线、触感刻度滑尺与快捷录入。 |
| **交接岛 (Weekend Handoff)** | 生活小岛 | [`seeds/weekend_handoff.json`](./seeds/weekend_handoff.json) | 置顶照护禁忌卡、3 列任务看板、可拖拽清单与零依赖离线单文件交接卡。 |
| **选择日志 (Decision Journal)** | 生活小岛 | [`seeds/decision_journal.json`](./seeds/decision_journal.json) | 把握度 × 影响力四象限联动、`CompareSlider` 预期/结果对比与两周后复盘提醒。 |
| **物品余生 (Object Afterlife)** | 生活小岛 | [`seeds/object_afterlife.json`](./seeds/object_afterlife.json) | 珍藏物品的保养与流转档案，支持离线转赠说明卡（零私有附件 ID 泄漏）。 |
| **小型规则试行 (Temporary Rule Lab)** | 生活小岛 | [`seeds/temp_rule_lab.json`](./seeds/temp_rule_lab.json) | 14 天慢仪式打卡印章与「保留 / 调整 / 废止」显式裁决流程。 |
| **个人说明书 (User Manual of Me)** | 生活小岛 | [`seeds/user_manual.json`](./seeds/user_manual.json) | 多视角切换、可拖拽偏好卡片与经用户显式确认才写入的偏好收件箱。 |
| **咖啡因雷达 (Caffeine Tracker)** | 日常追踪 | [`seeds/caffeine_tracker.json`](./seeds/caffeine_tracker.json) | 实时半衰期体内残留（`hours_since`）、50mg 安心入睡曲线、近 7 日柱图与快捷 Chips + 行内自定义表单。 |
| **极简日常记账 (Daily Ledger)** | 日常追踪 | [`seeds/daily_ledger.json`](./seeds/daily_ledger.json) | 相对月份翻页（`state.month_offset`、`in_month`）、120ms 防抖搜索、预算球、分类占比条与严格金额校验。 |
| **习惯与健身打卡 (Habit Pulse)** | 日常追踪 | [`seeds/habit_pulse.json`](./seeds/habit_pulse.json) | 本地日历连续天数 `streak(checked_at)`、矿物弹珠罐、停表计时、一键打卡/撤销 `branch` 动作与近 7 日趋势图。 |

### 实时塑形闭环

无论是从零生成新岛（`⌘⇧N`）还是点选现有卡片/节点定向微调（`⌘J`），都走同一套确定性安全闭环：

1. **真 Point-to-Edit 与控制反转 Step Loop**：全树命中测试与面包屑上溯支持直接点选任意卡片或嵌套节点后再打开 Shaper（`⌘J`）。Swift 原生 `async/await`（`URLSession`）驱动同步 Rust `begin_shape` / `step_shape` / `refine_shape` 状态机（`NeedLlm` / `ReadyForPreview`），跨 FFI 零异步回调。
2. **确定性修复、四道校验闸门与自动自愈**：先执行安全的确定性归一化/修复规则，再将每个候选方案送入四道静态与实库闸门。**Gate 3** 使用 `rusqlite::backup::Backup` 在 `:memory:` 影子库上试跑真实数据，并对报错强脱敏。每轮塑形最多 **6 次尝试**：初次尝试加最多 **5 次自愈重试**。
3. **真实数据 Ghost 沙箱预览**：通过 `GhostPreviewBanner` 直接用你的本地真实 SQLite 数据渲染候选版本与变更摘要，确认无误再点击「应用新版本」或随时「放弃」。
4. **Time Machine 无损回滚（`⌘⇧T`）**：每次演进写入不可变 `revisions` 记录；回滚时同样经 **Gate 2 + Gate 3** 实库校验后再推进 `head_rev_id`，绝不删除任何 `records` 数据行，并提供 Day-1 全量 JSON 逃生舱导出。

[官网演示](./site/README.md#reproduce-the-native-media)使用真实 HolmKit 视图截图、合成 SQLite 记录和脚本模型输出。应用内置无需密钥的脚本塑形演示；自由描述修改需要配置模型。当前原生应用含中文标签。

---

## 架构设计

```mermaid
flowchart LR
    Shell["真原生薄壳\nSwiftUI (iOS 18+ / macOS 15+) · Jetpack Compose (预览)"]
    FFI["UniFFI 扁平 Arena\nHolmEngine · FlatResolvedNode · snapshot_seq"]
    Core["holm-core（12 个同步 Rust Crates）\nholm-ir · holm-expr · holm-runtime · holm-validator · holm-sync · holm-html · holm-cli · holm-eval"]
    Store["本地存储与 Shaper 状态机\nSQLite WAL (Backup) · Step-Loop BYOK Shaper"]

    Shell -- "Action 动作与 120ms 防抖状态" --> FFI
    FFI -- "扁平 Arena 快照" --> Shell
    FFI <--> Core
    Core <--> Store
    Shell <-- "控制反转 BYOK (Keychain + URLSession)" --> Store
```

<details>
<summary>仓库目录结构（12 个 Rust Crates + Apple 多平台工程）</summary>

```text
holm/
├── LICENSE                           # MIT 许可证（Copyright (c) 2026 tony-sha）
├── rust-toolchain.toml               # 跟随 stable 的 Rust 工具链与 Apple targets
├── Cargo.toml                        # Rust workspace 根配置（12 个 crates，MIT 许可）
├── crates/
│   ├── holm-ir/                      # IR v1.0（38 个冻结 ViewNodeKind 原语）、HolmValue、Patch 与 Diff
│   ├── holm-expr/                    # 两级公式沙箱、streak/月份函数、RefreshPolicy 分析
│   ├── holm-storage/                 # SQLite WAL、Hybrid JSONB、field_hlcs_json、oplog、Backup 与 JSON 导出
│   ├── holm-sync/                    # 纯同步零知识 E2EE 增量同步引擎（XChaCha20-Poly1305、BIP-39）
│   ├── holm-runtime/                 # 五阶段 Query DAG 管线、扁平 ResolvedArena 与 Action 执行器
│   ├── holm-validator/               # 四道确定性校验闸门 + 强脱敏 DiagnosticError
│   ├── holm-agent-bridge/            # IR 裁剪、确定性修复、合成 Mock、Step Loop 自愈状态机与 Eval 运行器
│   ├── holm-model-hub/               # 显式选模、提供方预设、多协议编解码与诊断
│   ├── holm-html/                    # 纯 Rust 零网络单文件离线 HTML 编解码（双向导入导出）
│   ├── holm-cli/                     # 零网络 CLI + stdio MCP Server
│   ├── holm-ffi/                     # Mozilla UniFFI 扁平导出层（HolmEngine）与内置 uniffi-bindgen
│   └── holm-eval/                    # 离线优先 Golden Eval v2 评测框架与多模型运行器（零 tokio）
├── apple/
│   ├── Package.swift                 # Swift 6 Package（HolmCoreBinary、HolmCoreFFI、HolmKit、HolmMacApp、HolmSiteCapture）
│   ├── Holm.xcodeproj/               # 已入库的 macOS/iOS 多平台 Xcode 工程（由 scripts/gen_xcodeproj.py 生成）
│   ├── Config/                       # 共享 Base.xcconfig 与本地签名示例（LocalSigning.xcconfig 已 gitignore）
│   ├── HolmKit/
│   │   ├── Sources/HolmCoreFFI/      # build-xcframework.sh 生成的 UniFFI Swift 绑定
│   │   ├── Sources/HolmKit/          # Bridge、State、Primitives、DesignSystem、Shaper、ModelHub、Sync、Resources/Seeds
│   │   └── Tests/HolmKitTests/       # Swift 6 严格并发与 SQLite 真实端到端测试
│   ├── HolmApp/                      # Multiplatform SwiftUI 薄壳（Shared / iOS / macOS / Resources）
│   ├── HolmMacAppTests/              # macOS 侧边栏与桌面壳层测试
│   └── Frameworks/                   # gitignored：HolmCore.xcframework
├── android/                          # Jetpack Compose 原生 Android 应用、Glance 小组件与 UniFFI Kotlin 绑定
├── packaging/                        # Homebrew Cask、iOS TestFlight 模板与本地化 UniFFI MPL-2.0 协议全文
├── fastlane/                         # F-Droid / IzzyOnDroid 双语应用商店元数据与更新日志
├── seeds/                            # 9 座内置小岛（6 座生活小岛 + 3 座经典日常追踪）
├── evals/                            # 10 条确定性用例 + 20 条 Golden Eval v2 + 脱敏报告
├── site/                             # 双语静态官网源码（英文 `/` + 中文 `/zh/`）
├── scripts/                          # bootstrap、build-xcframework、gen_xcodeproj、package-macos-app/dmg、check
├── docs/                             # 架构设计、发布文档与校验快照
├── .github/                          # Issue 模板与 CI 工作流（网站 + Rust/种子）
├── CONTRIBUTING.md                   # 本地环境、开发规范与 PR 清单
└── SECURITY.md                       # 隐私边界、Keychain 隔离与漏洞反馈渠道
```

</details>

---

## 本地优先隐私承诺

Holm 将本地隐私视为不可妥协的架构不变量（详见 [`SECURITY.md`](./SECURITY.md)）：

- **零遥测、零埋点**：没有任何统计分析 SDK、崩溃上报器或后台联网信标。
- **记录行保留在本地**：外部 BYOK 请求包含用户指令及历史、裁剪后的局部 IR、`SchemaSpec` 和最多 **3 条端侧合成 Mock 样本**（`MAX_SYNTHETIC_SAMPLES = 3`）；Gate 3 会对 SQLite 与公式报错脱敏。你自己粘贴到指令中的内容也会随请求发送。
- **密钥存储随签名方式变化**：`PlatformSecretStore` 在稳定 Team 签名构建中使用 Apple Keychain；ad hoc／未签名 macOS 构建使用明文 `~/Library/Application Support/Holm/secrets.json`，文件权限 `0600`、目录 `0700`。密钥不放入 SQLite 或 `UserDefaults`，但文件后端不等同于加密 Keychain。内置本地 Ollama（`http://localhost:11434/v1`）可避免远程模型调用。
- **本地存储与零知识 E2EE 同步**：数据持久化于本地 SQLite WAL（macOS 位于 `~/Library/Application Support/Holm/holm.sqlite`）。`holm-sync` 提供基于 XChaCha20-Poly1305、BIP-39 恢复词、字段级 HLC 与只写 `oplog` 的零知识端到端加密增量同步，支持用户自选文件夹（iCloud Drive / 本地目录）、WebDAV 与 S3 兼容存储；同步默认关闭，无任何 Holm 云端后端。
- **声明式执行**：静态编译原生代码 + 声明式 JSON IR 原语驱动，无 `eval()`、无 WebView、无动态代码下发或执行；不代表已通过应用商店审核。

---

## 路线图

- **Phase 0：Rust 核心底座与 Apple 同源双端** *（已落地）*
  - 同步 `holm-core` 引擎 + UniFFI `HolmCore.xcframework`
  - Swift 6 `HolmKit` 与 `HolmApp`（iOS 18+ / macOS 15+）：20 个原生原语渲染、BYOK Shaper（四道闸门 + 自愈）、Ghost 沙箱预览、Time Machine 无损回滚、全量 JSON 导出、3 个内置种子岛与 10 条确定性 Eval
- **Phase 1：E2EE 同步、桌面打磨、显式选模与 Golden Eval v2** *（已落地）*
  - `holm-sync` 零知识 E2EE 增量同步，支持文件夹（iCloud Drive / 本地）、WebDAV 与 S3 传输
  - 已入库的 `apple/Holm.xcodeproj` 多平台工程（macOS + iOS 18+，零 `xcodegen` 依赖）
  - 显式选模且无内置默认模型（`holm-model-hub`）、macOS 双栏外壳、对齐侧边栏操作、菜单栏微视图与 `⌘K` 命令面板
  - 真 Point-to-Edit 与面包屑上溯、确定性 IR 归一化/修复、`holm-eval` 评测引擎与 20 题 Golden Eval v2 套件
- **v0.2.0：多模型稳态、离线 HTML 流转与本地偏好记忆**
- **v0.3.0：Android 原生端、Archipelago 跨岛联动、纯本地提醒、主题引擎与模板画廊** *（已发布）*
- **v0.4.0：系统级 1 秒入口、12 套主题、9 大创意原语、离线快记与自然偏好记忆** *（已发布）*
  - **系统级入口与全端小岛排序**：macOS 菜单栏 v2（含默认关闭全局快捷键）、零 Rust 的 iOS 小组件与快捷指令、Android Glance 1.1.1 小组件与动态快捷方式，以及全三端自定义排序
  - **12 套主题矩阵与 9 大创意原语**：24 组 WCAG AA 明暗配色同源渲染于 SwiftUI / Compose / 离线 HTML；新增 `HeatmapGrid`（365 天年度切换）、`LiveTimer`、`Timeline`、`CoverShelf`、`KanbanBoard`、`QuadrantBoard`、`StampGrid`、`RandomPicker` 与纯本地 `MediaGallery`
  - **零 API Key 离线快记与自然偏好记忆**：纯 Rust 毫秒级快记（支持显式点击 AI 解析兜底），偏好记忆全面升级为自然语言录入与自动沉淀收件箱（告别手写 `key_slug`）
  - **12 模板双语画廊与分发基建**：24 份预构建中英离线 HTML 预览，新增条件化 Developer ID 签名公证、Homebrew Cask、F-Droid 配置、iOS `PrivacyInfo.xcprivacy`、Android R8 构建与 `THIRD_PARTY_LICENSES.md`
- **v0.5.0：内置 Pi-Style Agent Loop、智能填表、Obsidian 互通、本地 MCP 与物理微交互** *（已发布）*
  - **Pi-Style Agent Loop 与跨岛提问**：零 Node、零网络内核（`SQLite v7` + 26 工具），支持运行中纠偏、主题/布局沙箱预览、5 秒撤销与无缝衔接塑岛抽屉
  - **智能填表与端侧语音**：表单内一句话/去 EXIF 贴图识别、补全空项、快捷微调胶囊、撤销填充与 Apple / Android 端侧离线语音
  - **Obsidian 双向互通与 10 秒成岛**：安全 Markdown/Obsidian 同步与 CSV/TSV/JSON/MD 自动推导生成原生小岛
  - **13 工具零网络 MCP 与 0 秒布局微调**：独立 `holm-cli` MCP（逐岛权限锁）、演化故事与主题包、`ImagePinboard`/`Filmstrip`/`CompareSlider`、3× 灯箱、`TactileDial` 与可选轻音效引擎
- **v0.6.0：IR v1.0 正交样式 38 原语、灵动原语、问答钉首页、只读例行任务与今日空间** *（已发布）*
  - **IR v1.0 正交样式与 38 原语**：页面原型、`node_style` 修饰符、12 主题 4 项形态几何 Token、`LayoutFrame`（`bento_grid`/`tabs`/`carousel`/`view_lens`）、`VisualPlot`（7 种图形 + 标注 + 区间带）与零写入 Cross-Filter，三端及离线 HTML 同源渲染
  - **物理弹珠罐、动态矢量、微缩生态、手帐涂鸦**：确定性 2D 物理结算、实时数据矢量预设、昼夜晴雨生态、可拖拽拍立得墙与无元数据透明 PNG 涂鸦
  - **问答迷你图钉首页、只读例行任务与今日空间**：经 Rust Gate 1–4 验证的 `prepare_pin_mini_widget`、SQLite v8 纯本地只读 `RoutineInbox` 与去重提醒、三级本地封面生成器与多岛今日空间
- **v1.0.0：IR v1.0 契约冻结、9 座内置小岛、18 模板画廊与全端无障碍** *（当前版本）*
  - **IR v1.0 契约冻结与稳定性**：`docs/ir-v1.0-spec.md` 规范锁定、v0.5 夹具与 v1.0 内置小岛全量黄金兼容回归、空表安全数学表达式、原生 `VisualPlot` 真数据/区间带/参考线 FFI 链路以及性能/索引/E2EE 压测
  - **9 座内置小岛与 18 模板 / 36 预览画廊**：`decision_journal`、`life_lab`、`temp_rule_lab`、`weekend_handoff`、`object_afterlife`、`user_manual`、`caffeine_tracker`、`daily_ledger` 与 `habit_pulse`，双端浅色出版级纸面美学与中英文文案完全对齐
  - **全端无障碍与诚实打包**：Apple VoiceOver/键盘与 Android TalkBack/48dp 全覆盖，提供 ad hoc 签名 macOS DMG 与 Android 预览 APK（公证发行版、Intel Mac 与社区模板中心留待后续版本）

---

## 参与贡献与文档

欢迎提交 PR、Issue 或分享你的自建 Island 模板！开始前请先阅读 [`CONTRIBUTING.md`](./CONTRIBUTING.md)：

- [变更日志（CHANGELOG）](./CHANGELOG.md) 与 [IR v1.0 正式规范](./docs/ir-v1.0-spec.md)
- [一期工程详细设计方案（v3）](./docs/phase-1-design.md)
- [安全与隐私策略](./SECURITY.md)
- [提交 Bug 报告](./.github/ISSUE_TEMPLATE/bug_report.yml) 与 [功能建议 / Island 模板分享](./.github/ISSUE_TEMPLATE/feature_request.yml)
- [内置种子小岛](./seeds/)、[确定性 Eval 用例集](./evals/core_deterministic_cases.json)与 [Golden Eval v2](./evals/golden_cases_v2.json)
- **开源协议**：[MIT License](./LICENSE) — Copyright (c) 2026 tony-sha
