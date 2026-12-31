<div align="center">

<img src="./docs/assets/holm-icon.svg" alt="Holm 图标" width="84" height="84" />

# Holm

**面向 Claude Code 与 Codex 的真原生 A2UI / MCP 界面外壳 —— 本地优先，Apple 优先（macOS 15+ 与 iOS 18+）。**

[![Release](https://img.shields.io/badge/Release-v1.4.0-15584d?style=flat-square)](https://github.com/tony-sha/holm/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/tony-sha/holm/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/tony-sha/holm/actions/workflows/ci.yml)
[![Platforms](https://img.shields.io/badge/Platforms-macOS%2015%2B%20%C2%B7%20iOS%2018%2B-0EA5E9?style=flat-square)](#3-秒快速接入)
[![MCP](https://img.shields.io/badge/MCP-15%20%E5%B7%A5%E5%85%B7%20%2B%20ui%3A%2F%2F%20Apps-14B8A6?style=flat-square)](#agent--原生界面--人--agent)
[![IR v1.2](https://img.shields.io/badge/IR%20v1.2-44%20%E5%8E%9F%E7%94%9F%E5%8E%9F%E8%AF%AD-15584d?style=flat-square)](./docs/ir-v1.0-spec.md)
[![License: MIT](https://img.shields.io/badge/License-MIT-3B82F6?style=flat-square)](./LICENSE)
[![Website](https://img.shields.io/badge/%E5%AE%98%E7%BD%91-Holm-14B8A6?style=flat-square)](https://tony-sha.github.io/holm/zh/)
[![English](https://img.shields.io/badge/Docs-English-10B981?style=flat-square)](./README.md)

<p>
  <a href="https://tony-sha.github.io/holm/zh/">
    <img src="./site/assets/loop-01-mcp-bidirectional-panel-zh.webp" alt="Holm v1.4.0 真原生 Agent 外壳与不抢焦点 MCP 决策面板实录：浅色暖瓷与深林板岩双态免 API 密钥 macOS 外壳（Agent Shell Ready 欢迎卡）、带自动色板与预设的 Compare Options 决策面板（单一 Cancel Esc、Confirm Selection、Revise Options）、结构化 JSON 回传以及纯本地侧栏 Recent Decisions 最近决策台。" width="880" />
  </a>
</p>

*免 API 密钥 macOS 外壳（`Agent Shell Ready`） → 不抢焦点的北欧深松绿决策面板（色板、自动 hex 与预设） → 结构化 JSON 回传终端并在侧栏 `Recent Decisions` 本地留痕。*

`SwiftUI + Rust · 44 原生原语（ArtifactCanvas · NodeGraph · IntervalTrack · CodeDiff · LogStream · JsonTree）· 15 工具本地 MCP + ui:// Apps · A2UI v0.8/0.9/1.0 · SQLite v9 E2EE · 离线单文件 HTML`

[3 秒快速接入](#3-秒快速接入) · [指挥与验收原语](#指挥与验收原语) · [开发者原语](#开发者原语) · [Agent → 原生界面 → 人 → Agent](#agent--原生界面--人--agent) · [四大编码 Agent 工作台](#四大编码-agent-工作台) · [为什么选择真原生](#为什么选择真原生) · [默认内置工作台](#默认内置工作台开箱即用) · [本地优先隐私承诺](#本地优先隐私承诺) · [路线图](#路线图)

</div>

[![Indexed on TensorBlock MCP Index](https://mcp-index.tensorblock.co/v1/servers/github-tony-sha-holm-d664e7e5/badge.svg)](https://www.tensorblock.co/mcp/servers/github-tony-sha-holm-d664e7e5)
[![Glama 维护度 B](https://glama.ai/mcp/servers/tony-sha/holm/badges/score.svg)](https://glama.ai/mcp/servers/tony-sha/holm)
[![Official MCP Registry · io.github.tony-sha/holm](https://img.shields.io/badge/Official_MCP_Registry-io.github.tony--sha%2Fholm-15584d?style=flat-square)](https://registry.modelcontextprotocol.io/v0.1/servers/io.github.tony-sha%2Fholm/versions/latest)


---

**Holm**（古诺斯语：*水中小岛*）是一款基于 **SwiftUI + Rust**、**本地优先且 Apple 优先**的**真原生 A2UI 与 MCP 界面外壳**，专为 **Claude Code**、**Codex**、**Cursor**、**Claude Desktop** 等 AI 编码助手打造。告别把视觉验收、架构拓扑、耗时瀑布流、代码补丁和结构化审批硬塞进终端滚动日志或脆弱 WebView——Holm 通过零网络本地 stdio MCP Server（`holm mcp --allow-ui`）、44 原语 `IslandSpec IR v1.2`（100% 兼容 IR v1.0 / v1.1）上的纯 Rust 确定性 **A2UI（v0.8 / v0.9 / v1.0）** 适配器、**SQLite v9** 本地存储与可选零知识 **E2EE** 增量同步，以及**离线单文件 HTML**（`ui://` MCP Apps），在 macOS 15+ 上即时呈现真原生 SwiftUI 决策面板与持久化工作台（「小岛」）。

---

## 3 秒快速接入

在 **Apple 芯片 macOS 15+** 上安装 Holm（应用包已在 `/Applications/Holm.app/Contents/Helpers/holm` 内置签名后的 `holm` CLI，Homebrew Cask 会自动链接到 `PATH`）：

```bash
# 1. 通过 Homebrew Cask 安装 Holm.app 与内置 `holm` CLI
brew install --cask tony-sha/tap/holm

# 2. 一行命令接入 Claude Code（零依赖 npm 启动器，默认启用 `mcp --allow-ui`）
claude mcp add holm -- npx -y holm-mcp

# 3. 可选：安装主动触发的 Holm Agent Skill（skills.sh / Claude Code 插件）
npx skills add tony-sha/holm

# 4. 免 API Key 一键体验原生决策弹窗，或安全预览 Claude Code MCP 配置
holm demo
holm setup claude-code --with-hook
```

也可从 [GitHub 最新 Release](https://github.com/tony-sha/holm/releases/latest) 下载 `Holm-1.4.0-macos-arm64.dmg`（建议使用 `shasum -a 256 -c SHA256SUMS.txt` 校验）。

> **诚实签名说明：** `Holm-1.4.0-macos-arm64.dmg` 目前为 **ad-hoc 本地签名，未经 Developer ID 签名或公证**。首次打开前请核验 `SHA256SUMS.txt` 并阅读[安装与 Gatekeeper 指南](./docs/launch/INSTALL.md)；如遇 macOS Gatekeeper 隔离提示，可在确认校验值后执行 `xattr -cr /Applications/Holm.app`。

### Codex / Cursor / Claude Desktop MCP 配置

`npx -y holm-mcp` 启动本地 stdio MCP Server，默认开启 `--allow-ui`，禁止写入业务记录。传入 `--read-only` 可停用界面，也可按需显式开启 `--allow-write`、`--allow-shape` 或 `--allow-archive-export`。

**OpenAI Codex** 用户可在用户级配置文件 `~/.codex/config.toml` 中添加以下内容。

```toml
[mcp_servers.holm]
command = "npx"
args = ["-y", "holm-mcp"]
```

**Cursor / Claude Desktop** 使用以下 JSON 配置。

```json
{
  "mcpServers": {
    "holm": {
      "command": "npx",
      "args": ["-y", "holm-mcp"]
    }
  }
}
```

*（无需 Node.js 时也可直连应用内二进制：`"command": "/Applications/Holm.app/Contents/Helpers/holm", "args": ["mcp", "--allow-ui"]`。）*

- **Apple 优先平台策略：** **macOS 15+（Apple 芯片）** 是 `v1.4.0` A2UI / MCP 外壳主力端；**iOS 18+** 提供仓库内置多平台 Xcode 伴侣工程（`apple/Holm.xcodeproj`，需开发者签名）。**Android**（`Holm-1.0.0-android-preview.apk`，Jetpack Compose）保持冻结在 **`v1.0.0`** 预览基线。
- **开箱免 API Key：** 首次启动空库时，Holm 自动将 **4 座默认编码 Agent 工作台**（`Agent 审批中心`、`评测实验舱`、`Agent 任务收件箱`、`本地知识卡片`）装载到本地 SQLite WAL（`~/Library/Application Support/Holm/holm.sqlite`）。外部 MCP 面板、A2UI 渲染、本地公式、搜索与离线 HTML 均无需配置模型密钥；仅在使用应用内 AI Shaper 时才需要配置 BYOK 提供方或本机 Ollama。

<details>
<summary>从源码构建（Xcode 16+ / Swift 6 + Rust stable）与全量校验</summary>

**环境前置条件：**
- **Rust stable**：含 `rustfmt`、`clippy` 与 Apple 交叉编译目标（`aarch64-apple-darwin`、`aarch64-apple-ios`、`aarch64-apple-ios-sim`）
- **Xcode `16+` / Swift `6`**（macOS `15.0+` 与 iOS `18.0+` SDK）

```bash
git clone https://github.com/tony-sha/holm.git
cd holm
# 1. 检查工具链并补全缺失的 Rust Apple 编译目标
./scripts/bootstrap-env.sh
# 2. 编译 HolmCore.xcframework 与 UniFFI Swift 绑定
./scripts/build-xcframework.sh
# 3. 打包 build/Holm.app（内置 Contents/Helpers/holm）并启动
./scripts/run-macos.sh

# 可选：单独编译 CLI 二进制或运行全量仓库校验
cargo build --release -p holm-cli --bin holm
./scripts/check.sh
```

常用打包参数：

```bash
# 强制重新打包并启动（支持 --debug 或 --release；默认为 release）
./scripts/run-macos.sh --rebuild --debug

# 仅打包生成 build/Holm.app 不启动
./scripts/package-macos-app.sh --release
```

`./scripts/check.sh` 会校验全部 13 份内置种子的三端一致性、**12 个 Rust crates** 的 `cargo fmt` / `cargo clippy -D warnings` / `cargo test --workspace`（含 10 条确定性 Eval 与 20 条 Golden Eval v2）、Swift 6 严格并发测试（`-warnings-as-errors`）、`scripts/gen_xcodeproj.py --check` 及 `HolmMac` / `Holm`（iOS Simulator）的 `xcodebuild` 构建。

</details>

---

## 指挥与验收原语

<div align="center">
<p>
  <img src="./site/assets/loop-command-primitives.webp" alt="Holm v1.3.0 指挥与验收原语实录：ArtifactCanvas 前后对比点选打标、NodeGraph Kahn 分层 DAG 拓扑、IntervalTrack 层级耗时瀑布流，以及内置自定义想法输入框的 choice_cards，覆盖暖瓷白浅色与深林板岩暗色模式。" width="880" />
</p>
<p><em>3 大全新 IR v1.2 通用原语（<code>41 → 44</code>）搭配 MCP <code>choice_cards</code> 与统一 <code>selections</code> + <code>annotations</code> 回传信封 —— 暖瓷白浅色与深林板岩暗色真原生渲染。</em></p>
</div>

- **`artifact_canvas`（`HolmArtifactCanvasView`）**：2D 视觉验收画布（支持 `single`、`compare` 前后对比与 `gallery` 模式）、结果校验徽章（`pass`/`fail`/`warn`/`pending`）、安全本地图片加载，以及点图打标空间批注（`target_type: "point"`，含归一化 `x`/`y` 坐标）。
- **`node_graph`（`HolmNodeGraphView`）**：通用声明式拓扑视图（`dag`/`state`/`layers`，`lr`/`tb` 方向），内置确定性 Kahn 分层布局、状态徽章、节点选择与内联批注（`target_type: "node"`）。
- **`interval_track`（`HolmIntervalTrackView`）**：层级时间/成本/泳道瀑布流（`waterfall`/`swimlane`/`gantt`），支持父级折叠、指标徽章、区间详情检视与慢步骤标记（`target_type: "span"`）。
- **`choice_cards` 与统一回传信封**：结构化权衡对比卡片（`single`/`multi`），**默认开启 `allow_custom: true`** 自动提供「其他 / 我的想法」内联卡片（`target_id: "__custom__"`），在可自由调整大小的 **`880×760`** 浮动面板中将统一 `selections` + `annotations` JSON 回传给终端 Agent。

---

## 开发者原语

<div align="center">
<p>
  <img src="./site/assets/loop-dev-primitives.webp" alt="Holm v1.2.0 开发者原语实录：真原生 SwiftUI CodeDiff（单双栏切换）、分组筛选 LogStream 与可搜索 JsonTree，覆盖暖瓷白浅色与深林板岩暗色模式。" width="880" />
</p>
<p><em>3 大全新 IR v1.1 开发者原语（<code>38 → 41</code>）以暖瓷白浅色与深林板岩暗色真原生渲染 —— 零 WebView，零内联脚本。</em></p>
</div>

- **`code_diff`（`HolmCodeDiffView`）**：支持 Unified 单栏与 Split 双栏对比、双列行号、`+N` / `-M` 变更徽章、13 种语言单遍语法高亮、有界 LCS 差异计算、一键复制差异，并可直接嵌入 `request_human_decision` 浮动面板（`sections[].kind = "code_diff"`）。
- **`log_stream`（`HolmLogStreamView`）**：面向 CI、单测与评测的结构化日志流，支持 `::group::` 分组折叠、`All` / `Info` / `Warn` / `Error` 级别筛选胶囊、详情展开与 300ms SQLite WAL 实时热刷新。
- **`json_tree`（`HolmJsonTreeView`）**：可交互折叠 JSON 结构树，支持默认展开深度、实时键值过滤、一键全部展开/收起、复制 JSON、右键复制路径/值，以及防 XSS 的 `<details>` 离线 HTML 导出。
- **北欧深松绿视觉工艺与悬停清爽行操作**：在 SwiftUI 与离线 HTML 间统一暖瓷白（`#F6F7F2`）/ 深林板岩（`#111513`）与北欧深松绿（`#15584D` / `#4FB89C`），移除行内常驻蓝底方块按钮改用悬停显现操作 + 右键菜单，并彻底修复 Ghost 预览穿字与紧凑 `v2`/`v1` 时光机。

---

## Agent → 原生界面 → 人 → Agent

<div align="center">
<p>
  <img src="./site/assets/hero-15s-a2ui-ghost-timemachine-zh.webp" alt="Holm v1.2.0 15 秒实录：一句话描述修改，进入高对比不透明真实数据 SwiftUI Ghost 沙箱预览，一键应用，并通过紧凑 v2/v1 ⌘⇧T Time Machine 无损回滚。" width="880" />
</p>
<p><em>一句话描述修改 → 高对比 SwiftUI Ghost 沙箱预览 → 一键应用 → 紧凑 <code>v2</code>/<code>v1</code> <code>⌘⇧T</code> Time Machine 无损回滚。</em></p>
</div>

Holm v1.4.0 将你的本地 Mac 应用变成外部 AI 编码助手的零网络真原生界面层：

- **macOS 真原生双向决策面板（`request_human_decision`，`--allow-ui`）**：编码助手可在可自由调整大小的 **`880×760`** 浮动 SwiftUI 面板中组合全部 8 种区块（`kv`、`code_diff`、`log_stream`、`json_tree`、`artifact_canvas`、`node_graph`、`interval_track`、`choice_cards`），收集结构化选择与空间批注（`selections` + `annotations`）。底层经由 SQLite v9 本地私有信箱表（`mcp_panel_requests`，零 `oplog` / 同步污染）通信，纯 `std` stdin 监听完整支持 `notifications/cancelled` 取消、EOF 自动清理、竞态安全超时、FIFO 排队与脱敏本地审计日志。
- **纯 Rust 确定性 A2UI 适配器（`render_a2ui_island`，A2UI v0.8 / v0.9 / v1.0）**：在 `holm-ir` 内零网络将声明式 A2UI 界面确定性降级至 44 原语 `IslandSpec IR v1.2`（100% 兼容 IR v1.0 / v1.1），内置环路/深度/体积 DoS 防护；同时支持临时原生决策面板与经 Gate 1–4 校验的持久化工作台（默认 `dry_run`；`mode: "create"` 需显式开启 `--allow-shape`，新建岛默认锁定 `(1,0,0)` 只读权限并校验初始行）。
- **MCP Apps `ui://` 资源协议（`resources/list`、`resources/read`）**：默认以失效关闭的合成数据模式输出零网络单文件离线 HTML（`ui://holm/islands/<id>`，MIME `text/html;profile=mcp-app`；仅在显式传入 `--allow-archive-export` 时导出完整本地记录），受 1 MiB 上限与渐进式 `_meta.ui` 注解保护。
- **严格 15 工具白名单与官方 MCP Registry（`server.json`）**：`holm mcp` 暴露 **15 个工具**（6 个常驻只读/预演 + 5 个 `--allow-write` + 3 个 `--allow-shape` 含 `render_a2ui_island` + 1 个 `--allow-ui` `request_human_decision`）及 `resources/list`、`resources/read`；仓库根目录提供通过 Schema 校验的 [`server.json`](./server.json)（`io.github.tony-sha/holm`，`2025-12-11/server.schema.json`）。

---

## 四大编码 Agent 工作台

| 工作台场景 | MCP / A2UI 链路 | 在 macOS 本机获得的原生体验 |
| --- | --- | --- |
| **结构化审批流（Structured Approval Flows）** | `request_human_decision`（`--allow-ui`） | 浮动真原生 SwiftUI 确认与参数表单，适合危险迁移、发版闸门或 PR 决策，直接把类型化 JSON 回传 Claude Code / Codex。 |
| **实验与基准看板（Experiment & Benchmark Dashboards）** | `render_a2ui_island` + `VisualPlot` | 基于本地 SQLite 记录渲染实时舒适带、目标虚线与并排 `CompareSlider` 对比，经四道闸门校验，支持 Ghost 预览与 `⌘⇧T` Time Machine 回滚。 |
| **Agent 投递任务收件箱（Agent-Fed Task Inbox）** | `add_record` / `batch_add_records` / `quick_capture`（`--allow-write`） | 逐岛权限锁保护的任务收件箱，原生支持拖拽排序列表（`sortable`）、三列看板、防抖搜索与菜单栏微视图。 |
| **本地知识卡片（Local Knowledge Cards）** | `ui://holm/islands/<id>` + `export_html` | 可随手分享的零网络单文件离线 HTML 卡片（CSP `sha256-`，默认仅含合成数据）及 Apple 设备间可选零知识 E2EE 同步。 |

---

## 为什么选择真原生

| 核心维度 | Holm（`Rust 内核 + 真原生 SwiftUI`） | Electron / WebView | React Native / Flutter | 封闭低代码 / No-Code |
| --- | --- | --- | --- | --- |
| **Agent 到人的真原生界面** | macOS 浮动 MCP 决策面板（`request_human_decision` 支持全部 8 种区块含 `ArtifactCanvas`/`NodeGraph`/`IntervalTrack`/`ChoiceCards`/`CodeDiff`/`LogStream`/`JsonTree`）、确定性 A2UI → 44 个 SwiftUI 原语、系统快捷键（`⌘K` / `⌘J` / `⌘⇧N` / `⌘⇧T`）与 Apple Keychain | 沉重浏览器外壳或脆弱内嵌 WebView | JS 桥接或自绘画布，缺少桌面原生 MCP 面板外壳 | 厂商云端网页播放器 |
| **安全实时可塑性** | 四道确定性校验闸门（`:memory:` SQLite Backup 影子试跑）、自动自愈、真实数据 Ghost 沙箱预览与 Time Machine 无损回滚 | 运行时直改 HTML/JS 易破坏状态 | 结构性改动常需重新打包或热更受限 | 锁定厂商 Schema |
| **离线本地优先隐私** | 本地 SQLite v9 WAL（**16 张本地私有表**与同步硬隔离）、`ui://` 默认合成数据、显式 BYOK 或本机 Ollama | 常依赖云端后端或内嵌 Chromium | 需自行搭建本地数据库与隐私边界 | 数据与逻辑托管云端 |
| **零网络同步 Rust 内核** | **100% 核心逻辑沉淀在 12 个同步 Rust crates**（`holm-ir`、`holm-expr`、`holm-storage`、`holm-sync`、`holm-runtime`、`holm-validator`、`holm-agent-bridge`、`holm-model-hub`、`holm-html`、`holm-cli`、`holm-ffi`、`holm-eval`） | 复用 Web 产物但 OS 胶水分散 | 底层数据与同步桥接常重复维护 | 黑盒私有运行时 |

---

## 默认内置工作台（开箱即用）

首次启动空库时，Holm 会在 [`./seeds/`](./seeds/) 预装 **4 座免密钥离线编码 Agent 工作台**，支持中英双向本地化显示并可一键导出单文件离线 HTML：

| 默认工作台 | 布局与主题 | 定义文件 | 核心能力展示 |
| --- | --- | --- | --- |
| **Agent 审批中心 (Agent Approvals)** | `hero_cockpit` · 原生 · 深松绿 | [`seeds/agent_approvals.json`](./seeds/agent_approvals.json) | 结构化 MCP 审批台账、实时 `CodeDiff` 补丁预览、可搜索 `JsonTree` 决策树、客户端筛选胶囊与悬停清爽行操作。 |
| **评测实验舱 (Eval Cockpit)** | `hero_cockpit` · 原生 · 深松绿 | [`seeds/eval_cockpit.json`](./seeds/eval_cockpit.json) | `VisualPlot` P95 延迟舒适带与 120ms/80ms SLA 红线、分组折叠 `LogStream` 评测日志流、`CompareSlider` 基线对比与 `log_eval_run` 表单。 |
| **Agent 任务收件箱 (Agent Task Inbox)** | `workbench_split` · 柔光玻璃 · 深松绿 | [`seeds/agent_task_inbox.json`](./seeds/agent_task_inbox.json) | `NaturalDraftCard` 一句话入队、动态三栏看板（待处理 / 进行中 / 已验收）与六点拖拽 `SortableList`。 |
| **本地知识卡片 (Local Knowledge Cards)** | `editorial_magazine` · 纸墨志 · 静谧板岩 | [`seeds/local_knowledge_cards.json`](./seeds/local_knowledge_cards.json) | 实时 `SearchBar` 检索架构决策与手册、MicroAtoms 时间轴卡片、可折叠 `add_card` 表单与 `ui://` 离线 HTML。 |

想体验个人生活与日常追踪小岛（选择日志、生活试验台、交接岛、小型规则试行、物品余生、个人说明书、咖啡因雷达、极简日常记账、习惯与健身打卡）？原有 9 份种子均完整保留于 [`./seeds/`](./seeds/)，全部 **18 套精选个人与经典模板**（36 份离线 HTML 预览）可在 [Holm 模板画廊](https://tony-sha.github.io/holm/zh/gallery/) 一键预览与克隆。

### 实时塑形闭环

无论是外部 Agent 通过 `render_a2ui_island` / `patch_island` 生成界面，还是你在 Holm 内点选卡片微调（`⌘J`）或新建小岛（`⌘⇧N`），全部经过同一套确定性安全闭环：

1. **真 Point-to-Edit 与控制反转 Step Loop**：全树命中测试与面包屑上溯支持直接点选任意卡片或嵌套节点（`⌘J`）；Swift `async/await`（`URLSession`）驱动同步 Rust `begin_shape` / `step_shape` / `refine_shape` 状态机（`NeedLlm` / `ReadyForPreview`）。
2. **确定性修复、四道校验闸门与自动自愈**：先执行安全归一化修复，再通过四道静态与实库闸门。**Gate 3** 用 `rusqlite::backup::Backup` 在 `:memory:` 影子库上试跑真实数据并脱敏报错（每轮最多 6 次尝试：初次 + 最多 5 次自愈重试）。
3. **真实数据 Ghost 沙箱预览**：`GhostPreviewBanner` 直接基于本地真实 SQLite 数据渲染候选界面与变更摘要，确认无误再「应用」或随时「放弃」。
4. **Time Machine 无损回滚（`⌘⇧T`）**：不可变 `revisions` 记录在回滚前经 Gate 2 + Gate 3 实库校验后再推进 `head_rev_id`，绝不删除任何一条 `records` 数据行。

---

## 架构设计

```mermaid
flowchart LR
    Agent["外部编码 Agent\nClaude Code · Codex · Cursor · Claude Desktop"]
    MCP["本地 stdio MCP + ui:// Apps\nHolm.app/Contents/Helpers/holm\n15 工具 · A2UI v0.8/0.9/1.0 · resources"]
    Core["holm-core（12 个同步 Rust Crates）\nholm-ir · holm-expr · holm-runtime · holm-validator · holm-sync · holm-html · holm-cli · holm-eval"]
    Shell["Apple 优先真原生 SwiftUI 外壳\nmacOS 15+（主力）· iOS 18+（伴侣）\nUniFFI 扁平 Arena · 浮动决策面板"]
    Store["SQLite v9 WAL（本地优先）\n16 张本地私有表（含 mcp_panel_requests）\n可选零知识 E2EE 增量同步"]

    Agent <-- "JSON-RPC 2.0 stdio" --> MCP
    MCP <--> Core
    Shell <-- "UniFFI 扁平 Arena 与动作" --> Core
    Core <--> Store
    Shell <-- "面板信箱水位监听 + BYOK URLSession" --> Store
```

<details>
<summary>仓库目录结构（12 个 Rust Crates、Apple 多平台工程与 MCP Registry）</summary>

```text
holm/
├── LICENSE                           # MIT 许可证（Copyright (c) 2026 tony-sha）
├── server.json                       # 官方 MCP Registry 清单（io.github.tony-sha/holm，v1.4.0）
├── packages/holm-mcp/                # 零依赖 npm stdio MCP 启动器（`npx -y holm-mcp`）
├── skills/holm-mcp/SKILL.md          # 主动触发 Agent Skill（`npx skills add tony-sha/holm`）
├── .claude-plugin/                   # Claude Code 原生插件与市场清单
├── rust-toolchain.toml               # 跟随 stable 的 Rust 工具链与 Apple targets
├── Cargo.toml                        # Rust workspace 根配置（12 个 crates，MIT 许可）
├── crates/
│   ├── holm-ir/                      # IR v1.2（44 原语，向后兼容 v1.0/v1.1）+ 纯 Rust 确定性 A2UI 适配器
│   ├── holm-expr/                    # 两级公式沙箱、streak/月份函数、RefreshPolicy 分析
│   ├── holm-storage/                 # SQLite v9 WAL（16 张本地私有表含 mcp_panel_requests）、oplog、Backup
│   ├── holm-sync/                    # 纯同步零知识 E2EE 增量同步引擎（XChaCha20-Poly1305、BIP-39）
│   ├── holm-runtime/                 # 五阶段 Query DAG 管线、扁平 ResolvedArena 与 Action 执行器
│   ├── holm-validator/               # 四道确定性校验闸门 + 强脱敏 DiagnosticError
│   ├── holm-agent-bridge/            # IR 裁剪、确定性修复、合成 Mock、Step Loop 状态机与 Eval 运行器
│   ├── holm-model-hub/               # 显式选模、提供方预设、多协议编解码与诊断
│   ├── holm-html/                    # 纯 Rust 零网络单文件离线 HTML 编解码（MCP Apps ui://）
│   ├── holm-cli/                     # 零网络 `holm` CLI + 15 工具 stdio MCP Server（内置于 Contents/Helpers/holm）
│   ├── holm-ffi/                     # Mozilla UniFFI 扁平导出层（HolmEngine）与内置 uniffi-bindgen
│   └── holm-eval/                    # 离线优先 Golden Eval v2 评测框架与多模型运行器（零 tokio）
├── apple/
│   ├── Package.swift                 # Swift 6 Package（HolmCoreBinary、HolmCoreFFI、HolmKit、HolmMacApp、HolmSiteCapture）
│   ├── Holm.xcodeproj/               # 已入库的 macOS 15+ / iOS 18+ 多平台 Xcode 工程（scripts/gen_xcodeproj.py）
│   ├── HolmKit/                      # UniFFI 绑定、44 个 SwiftUI 原语、McpDecisionPanel、Shaper、Sync
│   ├── HolmApp/                      # Multiplatform SwiftUI 薄壳（Shared / macOS / iOS / Resources）
│   └── HolmMacAppTests/              # macOS 外壳与侧边栏导航测试
├── android/                          # 冻结于 v1.0.0 预览基线的 Jetpack Compose Android 工程与 UniFFI Kotlin 绑定
├── packaging/                        # Homebrew Cask（含 `holm` binary 声明）、iOS 导出模板与 UniFFI MPL-2.0 全文
├── fastlane/                         # F-Droid / IzzyOnDroid 双语元数据（对应冻结 v1.0.0 Android 基线）
├── seeds/                            # 4 座默认编码 Agent 工作台 + 9 份生活与经典种子（IR v1.0）
├── evals/                            # 10 条确定性用例 + 20 条 Golden Eval v2 + 脱敏报告
├── site/                             # 双语静态官网源码（英文 `/` + 中文 `/zh/`，18 模板离线画廊）
├── scripts/                          # bootstrap、build-xcframework、package-macos-app/dmg、build/check-site、audit-launch
├── docs/                             # IR v1.0 正式规范、架构设计与安装/Gatekeeper 指南
├── .github/                          # Issue 模板与 CI 工作流
├── CONTRIBUTING.md                   # 本地环境、开发规范与 PR 清单
└── SECURITY.md                       # 隐私边界、Keychain 隔离与漏洞反馈渠道
```

</details>

---

## 本地优先隐私承诺

Holm 将本地隐私视为不可妥协的架构不变量（详见 [`SECURITY.md`](./SECURITY.md)）：

- **零遥测、零联网内核**：无任何统计分析 SDK、崩溃上报器或后台信标；`holm-ffi` 与 `holm-cli` 依赖树中零网络库。
- **SQLite v9 硬隔离（16 张本地私有表）**：`mcp_panel_requests`、`mcp_audit_log`、`mcp_island_permissions`、Agent 会话/例行任务及媒体引用永不写入 `oplog`，永不随同步离开本机。
- **失效关闭的 MCP 权限与 `ui://` 资源**：`holm mcp` 默认只读（0 写入）。写入记录需 `--allow-write` 且逐岛开启 `can_write_data=1`；塑形需 `--allow-shape`；原生决策面板需 `--allow-ui`；`ui://holm/islands/<id>` 默认仅输出合成数据，除非显式传入 `--allow-archive-export`。
- **BYOK 塑形时记录行留在本地**：外部 BYOK 请求仅含指令/历史、裁剪后的局部 IR、`SchemaSpec` 和最多 **3 条端侧合成 Mock 样本**（`MAX_SYNTHETIC_SAMPLES = 3`）；Gate 3 对报错做脱敏。内置本地 Ollama（`http://localhost:11434/v1`）可完全避免远程调用。
- **密钥存储随签名方式变化**：`PlatformSecretStore` 在稳定 Team 签名构建中使用 Apple Keychain；ad-hoc 签名 macOS 构建使用权限受限的 `~/Library/Application Support/Holm/secrets.json`（文件 `0600`、目录 `0700`），绝不存入 SQLite 或 `UserDefaults`。
- **可选零知识 E2EE 同步**：数据持久化于本地 SQLite WAL（`~/Library/Application Support/Holm/holm.sqlite`）。可选 `holm-sync` 使用 XChaCha20-Poly1305 与 BIP-39 恢复词，通过用户自选文件夹（iCloud Drive / 本地目录）、WebDAV 或 S3 兼容存储同步——无任何 Holm 云端后端。

---

## 路线图

- **Phase 0 & Phase 1：Rust 核心底座、Apple SwiftUI 双端、E2EE 同步与 Golden Eval v2** *（已落地）*
- **v0.2.0 – v0.4.0：离线 HTML 编解码、Android Compose 基线、12 套主题、9 大创意原语与系统级入口** *（已发布）*
- **v0.5.0：内置本地 Agent Loop、智能填表、Obsidian 互通与初代本地 MCP** *（已发布）*
- **v0.6.0：IR v1.0 视觉系统（38 原语）、灵动原语、问答钉首页与今日空间** *（已发布）*
- **v1.0.0：`IslandSpec IR v1.0` 契约冻结、9 座内置小岛、18 模板画廊与全端无障碍** *（已发布）*
  - 锁定 38 原语 IR v1.0 规范（`docs/ir-v1.0-spec.md`）、9 座双语内置小岛、5 大岛内录入原语、BYOK 云端语音转写、18 模板 / 36 份离线 HTML 画廊，以及冻结的 Jetpack Compose Android 预览基线（`Holm-1.0.0-android-preview.apk`）。
- **v1.1.0：真原生 A2UI / MCP 外壳、双向决策面板、MCP Apps `ui://` 与内置 CLI** *（已发布）*
  - **macOS 真原生双向 MCP 决策面板（`request_human_decision`、`--allow-ui`）**：由 SQLite v9 本地私有信箱（16 张本地私有表）与内容水位线过滤驱动。
  - **纯 Rust A2UI（v0.8 / v0.9 / v1.0）适配器（`render_a2ui_island`）**：确定性降级至冻结 38 原语 IR v1.0，附带四道闸门校验与 DoS 防护。
  - **15 工具本地 MCP Server + MCP Apps `ui://` 资源（`resources/list`、`resources/read`）**：默认失效关闭合成数据模式，新增官方 MCP Registry [`server.json`](./server.json)（`io.github.tony-sha/holm`）。
  - **内置 CLI 与 Homebrew Cask**：`Holm.app/Contents/Helpers/holm` 内置打包于 `Holm-1.1.0-macos-arm64.dmg`；Android 维持 `v1.0.0` 冻结预览基线。
- **v1.1.1：默认编码 Agent 工作台、`holm-mcp` npm 启动器、`SKILL.md` 与 Homebrew Tap 对齐** *（已发布）*
  - Apple 端首次启动默认进入 **4 座编码 Agent 工作台**（`Agent 审批中心`、`评测实验舱`、`Agent 任务收件箱`、`本地知识卡片`），内置中英双向本地化显示；原有 9 份生活/经典种子完整保留于磁盘与 18 模板画廊。
  - 新增零依赖 **`packages/holm-mcp`**（`npx -y holm-mcp`）、官方 MCP Registry `packages[]` 与 OIDC 自动发布工作流、主动触发 **`skills/holm-mcp/SKILL.md`** 与 `.claude-plugin/`，统一 `brew install --cask tony-sha/tap/holm` 及中英双语首屏双向面板实录。
- **v1.2.0：三大开发者原语（`38 → 41`）、北欧深松绿视觉工艺、悬停行操作与 Ghost/时光机修复** *（已发布）*
  - 全栈新增 **`code_diff`**、**`log_stream`** 与 **`json_tree`** 原生原语，覆盖 Rust（`IR v1.1`）、四道校验闸门、UniFFI、防 XSS 离线 HTML、A2UI 适配、`request_human_decision` 浮动面板、SwiftUI `HolmKit` 与四大默认编码工作台。
  - 将 macOS/iOS 与离线 HTML 视觉统一为 **北欧深松绿 + 暖瓷白**，移除行内蓝底方块改用悬停显现操作与右键菜单，彻底修复 `GhostPreviewBanner` 穿字与紧凑单调 `v2`/`v1` `TimeMachineView`，并同步焕新 `og-card.png` 与全套实录媒体。
- **v1.2.1：编码 Agent 默认提示文案对齐与 Split Diff 行号修复** *（已发布）*
  - 将 Apple 工作台默认占位与示例文案全面对齐编码 Agent 场景，修复 Split 对比模式右栏上下文行号，并在中英 README 加入 TensorBlock MCP Index 徽章。
- **v1.3.0：三大通用指挥与验收原语（`41 → 44`）、`choice_cards` 与统一 MCP 回传信封** *（已发布）*
  - 全栈新增 **`artifact_canvas`**（前后对比点图打标视觉验收）、**`node_graph`**（Kahn 分层 DAG/状态/分层拓扑）与 **`interval_track`**（层级瀑布流/泳道/甘特），覆盖 Rust（`IR v1.2`）、四道校验闸门、UniFFI、离线 HTML、A2UI 适配与 SwiftUI `HolmKit`。
  - 新增默认开启 `allow_custom: true`（「其他 / 我的想法」内联卡片）的 MCP **`choice_cards`**，并在可调整大小的 **`880×760`** 浮动面板中统一回传 **`selections` + `annotations`** 信封；同步新增 `loop-command-primitives.webp`、焕新 `og-card.png` 与升级 `skills/holm-mcp/SKILL.md`。
- **v1.3.1：非抢焦浮动 MCP 决策面板修复** *（已发布）*
  - 为 `McpDecisionPanelController` 添加 `.nonactivatingPanel` 与 `becomesKeyOnlyIfNeeded = true` 并改用 `orderFrontRegardless()`，让新到的 `request_human_decision` 面板可见浮出但不抢占终端或编辑器的键盘焦点。
- **v1.4.0：首分钟体验与外壳聚焦** *（当前版本）*
  - **免模型渐进式呈现与首分钟欢迎卡**：macOS 默认隐藏未配置的 BYOK 模型/对话栏/`Shape` 入口（配置任意模型后自动显示，iOS 保持不变），新增可关闭的 **Agent Shell Ready** 欢迎卡，提供一键复制 CLI 命令与零 SQLite 写入的进程内「Try a Live Panel」试玩预览。
  - **近期决策台与窗口唤起**：跨存储层、UniFFI 与 macOS 侧边栏新增只读历史 `list_recent_mcp_panel_requests`（「Recent Decisions」），并修复点击 `onOpenIsland` 时唤起主窗口到前台。
  - **智能默认值与零密钥 CLI**：新增 `choice_cards` 原生十六进制色板 `swatches`（支持 `#RRGGBB` 自动提取）、4 套领域 `preset`（`compare_options`、`visual_qa`、`blast_radius_gate`、`architecture_brief`）、`holm demo` 与默认只读的 `holm setup claude-code`。Developer ID 公证与 Intel Mac 打包留待后续版本。

---

## 参与贡献与文档

欢迎提交 PR、Issue 或分享你的工作台与 Island 模板！开始前请先阅读 [`CONTRIBUTING.md`](./CONTRIBUTING.md)：

- [变更日志（CHANGELOG）](./CHANGELOG.md) · [安装与 Gatekeeper 指南](./docs/launch/INSTALL.md) · [官方 MCP Registry `server.json`](./server.json)
- [IR v1.0 正式规范](./docs/ir-v1.0-spec.md) · [一期工程详细设计方案（v3）](./docs/phase-1-design.md)
- [安全与隐私策略](./SECURITY.md)
- [提交 Bug 报告](./.github/ISSUE_TEMPLATE/bug_report.yml) 与 [功能建议 / Island 模板分享](./.github/ISSUE_TEMPLATE/feature_request.yml)
- [内置种子小岛](./seeds/)、[确定性 Eval 用例集](./evals/core_deterministic_cases.json)与 [Golden Eval v2](./evals/golden_cases_v2.json)
- **开源协议**：[MIT License](./LICENSE) — Copyright (c) 2026 tony-sha
