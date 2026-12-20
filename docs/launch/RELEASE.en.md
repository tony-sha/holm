# Holm 0.1.0 — early preview (unpublished draft)

Maintainer checklist before using this text: replace the final revision and asset/checksum fields, settle licensing, rerun acceptance after feature integration, and select the truthful distribution paragraph below. Do not publish this checklist or the unused paragraph.

Holm is a local-first runtime for small personal native tools: a caffeine tracker, a daily ledger, and a habit tracker you can reshape as your routine changes. The current Apple interface uses SwiftUI on a shared Rust core and local SQLite storage.

## What you can try

- Three built-in islands with local records, expressions, charts and forms, without an API key for everyday tracking.
- True Point-to-Edit node selection with breadcrumb ascent, 20 native primitives, deterministic IR normalization/repair, Ghost preview before applying, Time Machine revisions and JSON export.
- Explicit model selection with no built-in default model, plus a built-in no-key scripted shaping demo through the real validation pipeline. Free-form shaping needs a model you select; the scripted demo is not a remote-model benchmark.
- Dual-pane macOS desktop shell with aligned sidebar actions, command palette (`⌘K`), Menu Bar micro-view, and keyboard shortcuts (`⌘J`, `⌘⇧N`, `⌘⇧T`).
- Pure synchronous zero-knowledge E2EE incremental sync (`holm-sync`, XChaCha20-Poly1305 / BIP-39 / field-level HLC) with Folder (iCloud Drive / local), WebDAV, and S3-compatible transports, plus a 20-case Golden Eval v2 suite (`holm-eval`).

The website is available in English and Simplified Chinese. The early native app still includes Chinese labels. The repository includes a checked-in multiplatform Xcode project (`apple/Holm.xcodeproj`) for macOS and iOS 18+; physical-device installation uses your own development signing. No App Store, TestFlight or prebuilt IPA is included. Android (Compose) and Intel Mac packaging are future work. Recheck this scope against the final integrated commit.

## Install

Supported source packaging target: **Apple silicon, macOS 15+**. See [installation and iPhone developer instructions](https://github.com/tony-sha/holm/blob/main/docs/launch/INSTALL.md).

**Source-only paragraph:** This release has no reviewed binary download. Build with full Xcode, Swift 6 and Rust stable using the linked instructions. The local development package is ad hoc signed and is not notarized.

**Binary paragraph, only if approved and attached:** Download `Holm-0.1.0-macos-arm64.dmg` and `SHA256SUMS.txt` from this release. Run `shasum -a 256 -c SHA256SUMS.txt` with both files in the same directory before mounting the image. State exactly whether this asset is Developer ID signed and notarized; do not reuse the source package's ad hoc verification as evidence. Include any known Gatekeeper limitation rather than recommending global security bypasses.

Final commit: **TO BE SET**. DMG SHA-256 (if included): **TO BE SET AFTER FINAL SIGNING / STAPLING**. Project license: **MIT License (Copyright (c) 2026 tony-sha)**. Matching third-party notices and source pointers must accompany any binary.

## Data and feedback

Records stay in local SQLite. An explicit shaping request sends your instruction, scoped structure/schema and synthetic examples to the model you select; do not include sensitive text in that instruction. Optional E2EE sync (`holm-sync`) encrypts incremental payloads client-side before writing to your chosen folder, WebDAV, or S3 transport. See [security and privacy](https://github.com/tony-sha/holm/blob/main/SECURITY.md).

Report reproducible bugs with platform, build revision and steps; remove personal data, credentials and local paths from screenshots and logs. Use the private security reporting channel for sensitive issues, after maintainers verify it is enabled.
