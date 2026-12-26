# Holm v1.0.0

> **Signing & verification notice:** `Holm-1.0.0-macos-arm64.dmg` is **ad hoc signed** (not Apple Developer ID signed or notarized). `Holm-1.0.0-android-preview.apk` is an unsigned minified Android preview APK. Verify `shasum -a 256 -c SHA256SUMS.txt` before opening and review [`docs/launch/INSTALL.md`](./INSTALL.md) for macOS Gatekeeper notes.

Holm is a local-first, AI-malleable native app runtime built with **SwiftUI, Jetpack Compose, and Rust**. Personal tools ("islands") run natively on your device backed by SQLite WAL, optional zero-knowledge E2EE sync, offline single-file HTML export/import, and a zero-network local MCP server.

## Highlights in v1.0.0

- **Frozen `IslandSpec IR v1.0` contract (38 primitives)**: Sealed `ViewNodeKind == 38`, backward-compatible across `"0.5"` and `"1.0"`, orthogonal `node_style`, 5 page archetypes, 12 curated themes, and full formal specification in [`docs/ir-v1.0-spec.md`](../ir-v1.0-spec.md).
- **9 built-in islands (6 life islands + 3 daily trackers, EN & ZH)**: `Life Lab`, `Weekend Handoff`, `Decision Journal`, `Object Afterlife`, `Temporary Rule Lab`, `User Manual of Me`, `Caffeine Tracker`, `Daily Ledger`, and `Habit Pulse`.
- **5 in-island capture primitives & sortable lists**: `QuickActionBar` with inline `custom_form`, `InlineComposer`, zero-data `PromptStarter`, `NaturalDraftCard`, slimmed `CompactForm` with hidden auto-managed system fields (`system: true`), and atomic drag-to-reorder lists (`sortable` + `reorder_records`).
- **BYOK cloud voice transcription & dynamic reasoning**: Record in-memory WAV audio and transcribe through your active OpenAI-compatible (`/audio/transcriptions`) or Gemini (`inlineData`) endpoint (with on-device dictation fallback), plus vendor-declared dynamic reasoning controls, transparent memory capsules, cross-island overview & links, and data-to-island import.
- **18-template / 36-preview offline gallery & accessibility**: Regenerated zero-network CSP `sha256-` offline HTML previews, VoiceOver / macOS full-keyboard / Android TalkBack + 48dp touch targets, and reduced-motion compliance.
- **Generic local gateway & vendored MPL-2.0 notices**: Loopback `:3425` OpenAI-compatible Local Gateway discovery with loopback-only placeholder auth isolation, plus vendored official Mozilla Public License 2.0 text for bundled UniFFI notices.

## Install

- **macOS 15+ (Apple silicon)**: Download `Holm-1.0.0-macos-arm64.dmg` and `SHA256SUMS.txt`, run `shasum -a 256 -c SHA256SUMS.txt`, mount the DMG, and drag `Holm.app` to `Applications`.
- **Android 8+**: Download `Holm-1.0.0-android-preview.apk` and verify against `SHA256SUMS.txt`.
- **iOS 18+ / Source build**: See [`docs/launch/INSTALL.md`](./INSTALL.md).

## Privacy & License

All records stay in local SQLite WAL. Explicit AI requests send only your instruction, scoped IR/schema, and up to 3 synthetic samples to the provider you choose. See [`SECURITY.md`](../../SECURITY.md) and [`LICENSE`](../../LICENSE) (MIT License, Copyright (c) 2026 tony-sha).
