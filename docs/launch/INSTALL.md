# Install and try Holm

[English README](../../README.md) · [中文说明](../../README.zh-CN.md)

## macOS source build (available now)

Use an Apple silicon Mac running macOS 15 or later, full Xcode (not only Command Line Tools), Swift 6, and Rust stable with `rustfmt` and `clippy`. The current XCFramework script builds arm64 macOS, arm64 iOS and arm64 iOS Simulator slices; it does not build Intel Mac. `rust-toolchain.toml` follows `stable`, rather than pinning a numeric compiler version; the bootstrap script's old 1.82 minimum is not a verified minimum for every resolved dependency. The first build needs network access for tools and dependencies.

```sh
git clone https://github.com/tony-sha/holm.git
cd holm
./scripts/bootstrap-env.sh
./scripts/build-xcframework.sh
./scripts/package-macos-app.sh --release
open build/Holm.app
```

While the repository is private, cloning requires repository access. Public access starts only when the owner changes visibility. Holm is licensed under the [MIT License](../../LICENSE) (Copyright (c) 2026 tony-sha).

The package script currently makes an **ad hoc signed local app**. This is not Developer ID signing or notarization. Do not treat a successful `codesign --verify` as Gatekeeper approval. This guide does not require disabling Gatekeeper or clearing quarantine recursively. Use the source build for development while the public distribution path is being settled.

Open **Caffeine Tracker / 咖啡因雷达**, **Daily Ledger / 每日账本**, or **Habit Pulse / 习惯脉搏**. Add an entry and quit/reopen to see local persistence. The app currently contains Chinese labels; website translation does not imply a fully localized app.

Daily tracking needs no API key. For an offline scripted shaping walkthrough, use the command palette (`⌘K`) demo action or the Shaper (`⌘J`) demo entry. It modifies the caffeine island through the real validation/preview pipeline with scripted model output. For free-form AI changes, open **模型与渠道 / Models and Channels** and explicitly select a provider and model (no built-in default model is assumed); availability and quality depend on the chosen model. Instructions are sent to that provider together with scoped structure, schema and synthetic examples. Avoid typing sensitive data into the instruction.

In the current ad hoc / unsigned macOS package, credentials use a plaintext local `secrets.json` file with mode `0600` under the app's `0700` support directory. Stable Team-signed builds use Keychain instead. Review this distinction before entering a key; no key is needed for the scripted demo.

## macOS binary (not published yet)

No GitHub Release assets existed at the inventory baseline. The website therefore links to source instructions, not a nonexistent DMG or `/releases/latest`.

For a private packaging rehearsal on the build Mac:

```sh
python3 scripts/package-macos-dmg.py --version 0.1.0
cd build/releases/0.1.0
shasum -a 256 -c SHA256SUMS.txt
hdiutil verify Holm-0.1.0-macos-arm64.dmg
```

This creates `Holm-0.1.0-macos-arm64.dmg`, `SHA256SUMS.txt`, and `build-info.json`. The DMG carries the app, installation status, dependency inventory, source pointers and preserved dependency license texts. It is explicitly a **private rehearsal**, not an approved public binary. The helper does not sign with a personal identity, notarize, upload, tag or publish. The app's embedded version must match the requested DMG version. After distribution signing is introduced, review/update this helper; it currently rejects a non-ad-hoc input to avoid silently mislabeling an altered signing pipeline.

For a future public release, download the DMG and checksum file from the same reviewed release, verify the SHA-256 checksum before mounting, and follow its actual signing/Gatekeeper notes. Do not invent a release URL before the assets exist.

## iPhone developer install

**Developer path only; no prebuilt IPA, App Store, TestFlight or verified fresh-device installation is provided.** The repository includes a checked-in multiplatform Xcode project (`apple/Holm.xcodeproj`, generated via `scripts/gen_xcodeproj.py` with zero `xcodegen` dependency) covering `HolmMac` (macOS 15+) and `Holm` (iOS 18+). Simulator compilation/typechecking is distinct from physical-device installation.

1. On a Mac with Xcode, run bootstrap and XCFramework generation as above.
2. Copy `apple/Config/LocalSigning.xcconfig.example` to the gitignored `apple/Config/LocalSigning.xcconfig` (or run `./scripts/setup-ios-project.sh`) and set your own `DEVELOPMENT_TEAM` and a unique `HOLM_BUNDLE_ID_PREFIX`.
3. Open `apple/Holm.xcodeproj`, select the `Holm` scheme and your connected iPhone, enable Developer Mode on iOS as requested, and let Xcode manage development signing under your account.
4. Build and run; confirm the three islands, local records, explicit model selection, and optional E2EE sync folder settings. Device signing and provisioning must be verified on that device before advertising installation as accepted.

No personal Team ID, certificate, provisioning profile or key belongs in the repository. Apple device requirements and entitlements may vary by account and device; the owner must verify this developer path before offering a public iPhone download.

## 中文快速开始

当前可用的是 **Apple 芯片 Mac 的源码构建**：macOS 15+、完整 Xcode、Swift 6、Rust stable。按本文首段命令克隆、检查工具链、生成 XCFramework、打包并启动即可；私库期间仍需仓库权限。首次构建需要下载依赖，不能承诺“30 秒安装”。

应用含中文标签，三个种子小岛的日常记录无需密钥。`⌘K` 命令面板或 `⌘J` Shaper 中可运行无需密钥的脚本演示；自由描述修改则需要自己配置模型。数据存于本地，但你输入的模型指令会发给所选提供方。

目前没有公开 Release 二进制；本地 DMG 是 **ad hoc 签名、未公证的私下打包演练**。`codesign` 验证成功不等于 Gatekeeper 验收。iPhone 已有入库的多平台 Xcode 工程（`apple/Holm.xcodeproj`），通过 gitignored 的 `apple/Config/LocalSigning.xcconfig` 配置自己的开发签名和设备开发者模式即可真机运行；不含 App Store/TestFlight 分发。项目采用 **MIT 许可证**（Copyright (c) 2026 tony-sha）。
