# Holm v1.0.0

> **签名与校验说明：** `Holm-1.0.0-macos-arm64.dmg` 为 **ad hoc 签名**（未经 Apple Developer ID 签名或公证）；`Holm-1.0.0-android-preview.apk` 为未签名的 R8 精简 Android 预览包。打开前请先运行 `shasum -a 256 -c SHA256SUMS.txt` 校验，并参阅 [`docs/launch/INSTALL.md`](./INSTALL.md) 中的 Gatekeeper 说明。

Holm 是基于 **SwiftUI、Jetpack Compose 与 Rust** 构建的本地优先、AI 可塑原生小工具引擎。每一座「小岛」都以真原生控件运行在你的设备上，内置本地 SQLite WAL、可选零知识端到端加密同步、离线单文件 HTML 导入导出与零网络本地 MCP 服务。

## v1.0.0 核心发布内容

- **冻结 `IslandSpec IR v1.0` 契约（38 个原生原语）**：`ViewNodeKind == 38` 封顶，永久向后兼容 `"0.5"` 与 `"1.0"`，含正交 `node_style`、5 种页面原型、12 套主题与完整正式规范 [`docs/ir-v1.0-spec.md`](../ir-v1.0-spec.md)。
- **9 座内置小岛（6 座生活小岛 + 3 座日常追踪，中英双语）**：`生活试验台`、`交接岛`、`选择日志`、`物品余生`、`小型规则试行`、`个人说明书`，搭配`咖啡因雷达`、`极简日常记账`与`习惯与健身打卡`。
- **5 大岛内轻录入原语与可拖拽排序列表**：`QuickActionBar`（含行内 `custom_form`）、`InlineComposer`、空态 `PromptStarter`、`NaturalDraftCard`、自动隐藏系统字段（`system: true`）的精简 `CompactForm`，以及原子持久化拖拽排序 `List`（`sortable` + `reorder_records`）。
- **BYOK 云端语音转写与动态推理档位**：内存录制 WAV 并直接调用当前活跃 OpenAI 兼容（`/audio/transcriptions`）或 Gemini（`inlineData`）端点转写（保留系统端侧听写切换）；同时支持厂商动态推理档位、透明化 AI 记忆胶囊、跨岛概览与关联、以及外部数据导入成岛。
- **18 模板 / 36 预览离线画廊与全端无障碍**：重新生成零外链 CSP `sha256-` 离线 HTML 预览，完善 VoiceOver / macOS 全键盘 / Android TalkBack + 48dp 触控热区与减弱动态效果支持。
- **通用本机网关与合规许可**：统一回环 `:3425` 通用本机网关自动发现与回环鉴权隔离，并在安装包内附带官方 Mozilla Public License 2.0 协议全文以合规涵盖 UniFFI 依赖。

## 安装方式

- **macOS 15+（Apple 芯片）**：下载 `Holm-1.0.0-macos-arm64.dmg` 与 `SHA256SUMS.txt`，执行 `shasum -a 256 -c SHA256SUMS.txt` 校验后挂载并将 `Holm.app` 拖入 `Applications`。
- **Android 8+**：下载 `Holm-1.0.0-android-preview.apk` 并对照 `SHA256SUMS.txt` 校验。
- **iOS 18+ / 源码构建**：详见 [`docs/launch/INSTALL.md`](./INSTALL.md)。

## 隐私与许可

所有记录留在本地 SQLite WAL。仅在你主动发起 AI 请求时，才将指令、局部 IR/Schema 与最多 3 条合成样本发送给你显式选择的模型提供方。详见 [`SECURITY.md`](../../SECURITY.md) 与 [`LICENSE`](../../LICENSE)（MIT License，Copyright (c) 2026 tony-sha）。
