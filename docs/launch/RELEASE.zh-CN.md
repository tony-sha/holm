# Holm 0.1.0 — 早期预览（未发布草稿）

负责人使用前：补齐最终提交、附件和校验值，完成许可决定，在功能合流后重新验收，再选择下面符合实际的分发段落。发布时删除本清单和未采用的段落。

Holm 是面向个人日常工具的本地优先原生引擎。咖啡因雷达、每日账本和习惯脉搏，都可以随着你的习惯继续塑形。当前 Apple 界面采用 SwiftUI，共用 Rust 核心和本地 SQLite 存储。

## 当前可以体验

- 三个内置小岛，支持本地记录、公式、图表与表单；日常记录无需 API 密钥。
- 真 Point-to-Edit 节点点选与面包屑上溯、20 个原生原语、确定性 IR 归一化/修复、Ghost 预览、Time Machine 版本历史与 JSON 导出。
- 显式选模（无内置默认模型），内置无需密钥的脚本塑形演示并经过真实校验流程。自由描述修改需要你选择的模型；脚本演示不是远程模型效果评测。
- macOS 双栏桌面外壳、对齐侧边栏操作、命令面板（`⌘K`）、菜单栏微视图与快捷键（`⌘J`、`⌘⇧N`、`⌘⇧T`）。
- 纯同步零知识 E2EE 增量同步引擎（`holm-sync`，XChaCha20-Poly1305 / BIP-39 / 字段级 HLC），支持文件夹（iCloud Drive / 本地）、WebDAV 与 S3 兼容存储，以及 20 题 Golden Eval v2 套件（`holm-eval`）。

官网提供英中双语，早期原生应用仍含中文标签。仓库已内置 macOS / iOS 18+ 多平台 Xcode 工程（`apple/Holm.xcodeproj`）；真机安装使用你自己的开发签名，不含 App Store、TestFlight 或预构建 IPA。Android（Compose）与 Intel Mac 打包仍属未来工作。请按最终合流提交重新核对这一范围。

## 安装

当前源码打包目标：**Apple 芯片、macOS 15+**。详见[安装与 iPhone 开发者说明](https://github.com/tony-sha/holm/blob/main/docs/launch/INSTALL.md)。

**仅源码版本采用：** 本次发布没有已验收的二进制下载。请按文档使用完整 Xcode、Swift 6 和 Rust stable 构建。本地开发包为 ad hoc 签名，未公证。

**仅在二进制获批并实际附加后采用：** 下载本 Release 的 `Holm-0.1.0-macos-arm64.dmg` 和 `SHA256SUMS.txt`，放在同一目录中，先运行 `shasum -a 256 -c SHA256SUMS.txt`，再挂载镜像。准确说明该附件是否经过 Developer ID 签名与公证；不能用本地 ad hoc 验证代替。若有 Gatekeeper 限制，请如实披露，不推荐全局关闭安全措施。

最终提交：**待填写**。DMG SHA-256（若提供）：**最终签名／staple 后填写**。项目许可证：**MIT License（Copyright (c) 2026 tony-sha）**。二进制需附匹配的第三方声明与源码来源。

## 数据与反馈

记录保存在本地 SQLite。主动塑形时，你的指令、相关结构／Schema 和合成样本会发送给你选择的模型；请勿在指令中输入敏感信息。可选的 E2EE 同步（`holm-sync`）会在写入自选文件夹、WebDAV 或 S3 传输前于端侧完成加密。详见[安全与隐私策略](https://github.com/tony-sha/holm/blob/main/SECURITY.md)。

报告可复现问题时，请附平台、构建提交和操作步骤，并去除截图／日志中的个人数据、凭据和本机路径。敏感问题使用经维护者确认已启用的私密安全报告渠道。
