# Install and try Holm (v1.0.0)

[English README](../../README.md) · [中文说明](../../README.zh-CN.md)

## Prebuilt Downloads (GitHub Releases)

Holm v1.0.0 publishes two open-source binaries on [GitHub Releases](https://github.com/tony-sha/holm/releases/tag/v1.0.0):

1. **macOS 15+ (Apple silicon)**: `Holm-1.0.0-macos-arm64.dmg` — **ad hoc signed** (not Developer ID signed or notarized).
2. **Android 8+ (Preview APK)**: `Holm-1.0.0-android-preview.apk` — native Jetpack Compose app with zero Google Play Services dependencies.
3. **Checksums**: `SHA256SUMS.txt` covering both artifacts.

### Verify Before Opening

Download the binary and `SHA256SUMS.txt` into the same directory and verify the SHA-256 digest first:

```sh
shasum -a 256 -c SHA256SUMS.txt
hdiutil verify Holm-1.0.0-macos-arm64.dmg
```

**macOS Gatekeeper note:** Because `Holm-1.0.0-macos-arm64.dmg` is ad hoc signed and not notarized with an Apple Developer ID, macOS Gatekeeper will warn on first launch. Open the DMG, drag `Holm.app` to `Applications`, then right-click (Control-click) `Holm.app` → **Open** (or allow it once under **System Settings → Privacy & Security**). We do not recommend disabling Gatekeeper globally.

## macOS Source Build

Use an Apple silicon Mac running macOS 15 or later, full Xcode (not only Command Line Tools), Swift 6, and Rust stable with `rustfmt` and `clippy`. The current XCFramework script builds `arm64` macOS, `arm64` iOS, and `arm64` iOS Simulator slices; it does not build Intel Mac. `rust-toolchain.toml` follows `stable`. The first build requires network access for toolchain targets and dependencies.

```sh
git clone https://github.com/tony-sha/holm.git
cd holm
./scripts/bootstrap-env.sh
./scripts/build-xcframework.sh
./scripts/package-macos-app.sh --release
open build/Holm.app
```

Holm is licensed under the [MIT License](../../LICENSE) (Copyright (c) 2026 tony-sha). Third-party dependency notices—including the verbatim Mozilla Public License 2.0 text for UniFFI (`packaging/licenses/UniFFI-MPL-2.0.txt`)—are bundled inside the DMG and documented in [`THIRD_PARTY_LICENSES.md`](../../THIRD_PARTY_LICENSES.md).

To build the DMG locally:

```sh
python3 scripts/package-macos-dmg.py --version 1.0.0 --require-mpl-text
cd build/releases/1.0.0
shasum -a 256 -c SHA256SUMS.txt
hdiutil verify Holm-1.0.0-macos-arm64.dmg
```

## First Launch (Zero API Key Required)

On first launch against an empty database, Holm installs **all 9 built-in islands** (6 life islands + 3 daily trackers: **Life Lab**, **Weekend Handoff**, **Decision Journal**, **Object Afterlife**, **Temporary Rule Lab**, **User Manual of Me**, **Caffeine Tracker**, **Daily Ledger**, and **Habit Pulse**). Everyday tracking, expressions, charts, sortable lists, local reminders, and revision history work completely offline with zero API key.

For an offline scripted shaping walkthrough, open the command palette (`⌘K`) or Shaper (`⌘J`) demo action. For free-form AI shaping or cloud voice transcription, open **AI Settings / AI 设置** and explicitly select a provider and model (supports OpenAI, Anthropic, Gemini, DeepSeek, OpenRouter, or local Ollama / LM Studio / MLX / Local Gateway). Instructions are sent only to the provider you choose, together with scoped structure, schema, and synthetic examples—avoid typing sensitive secrets into free-form prompts.

In ad hoc / unsigned macOS builds, credentials are stored in plaintext `~/Library/Application Support/Holm/secrets.json` (mode `0600`, directory `0700`). Stable Team-signed builds use Apple Keychain. Review [`SECURITY.md`](../../SECURITY.md) for details.

## iPhone Developer Install

**Developer path only; no prebuilt IPA, App Store, or TestFlight build is provided.** The repository includes a checked-in multiplatform Xcode project (`apple/Holm.xcodeproj`, generated via `scripts/gen_xcodeproj.py`) covering `HolmMac` (macOS 15+) and `Holm` (iOS 18+).

1. On a Mac with Xcode, run `./scripts/bootstrap-env.sh` and `./scripts/build-xcframework.sh`.
2. Copy `apple/Config/LocalSigning.xcconfig.example` to the gitignored `apple/Config/LocalSigning.xcconfig` (or run `./scripts/setup-ios-project.sh`) and set your own `DEVELOPMENT_TEAM` and a unique `HOLM_BUNDLE_ID_PREFIX`.
3. Open `apple/Holm.xcodeproj`, select the `Holm` scheme and your connected iPhone, enable Developer Mode on iOS if prompted, and build with your own development signing.
4. Confirm all 9 built-in islands, local records, explicit model selection, and optional E2EE sync settings.

## 中文快速开始

Holm v1.0.0 已在 [GitHub Releases](https://github.com/tony-sha/holm/releases/tag/v1.0.0) 提供开源二进制下载（Apple 芯片 macOS 15+ 的 `Holm-1.0.0-macos-arm64.dmg`、Android 8+ 的 `Holm-1.0.0-android-preview.apk` 与 `SHA256SUMS.txt`）。下载后请先执行 `shasum -a 256 -c SHA256SUMS.txt` 校验摘要。

macOS DMG 为 **ad hoc 本地签名、未经 Developer ID 签名或公证**。首次打开如遇 Gatekeeper 提示，请右键点击 `Holm.app` 选择「打开」（或在「系统设置 → 隐私与安全性」中单次放行），不建议全局关闭 Gatekeeper。

如需从源码构建（Apple 芯片 Mac、macOS 15+、完整 Xcode、Swift 6、Rust stable），按本文首段命令克隆、检查工具链、生成 XCFramework、打包并启动即可。首次启动自动装载全部 **9 座内置小岛**，日常记录无需 API Key；使用自由塑形或云端语音转写时再在「AI 设置」中显式选择提供方与模型。项目采用 **MIT 许可证**（Copyright (c) 2026 tony-sha）。
