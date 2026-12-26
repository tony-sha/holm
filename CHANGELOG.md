# Changelog

All notable changes to Holm are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.0.0] - 2026-12-26

### Added
- **Frozen `IslandSpec IR v1.0` contract**: Locked `ViewNodeKind == 38`, backward-compatible across `"0.5"` and `"1.0"`, with formal specification in `docs/ir-v1.0-spec.md`.
- **9 built-in islands (EN & ZH)**: Added 6 life islands (`Life Lab`, `Weekend Handoff`, `Decision Journal`, `Object Afterlife`, `Temporary Rule Lab`, `User Manual of Me`) alongside `Caffeine Tracker`, `Daily Ledger`, and `Habit Pulse`.
- **5 in-island capture primitives & sortable lists**: Added orthogonal capture ergonomics (`QuickActionBar` + inline `custom_form`, `InlineComposer`, zero-data `PromptStarter`, `NaturalDraftCard`, slimmed `CompactForm` with auto-managed hidden `system: true` fields) and atomic drag-to-reorder lists (`sortable` + `HolmEngine::reorder_records`).
- **BYOK cloud voice transcription**: Added in-memory WAV recording and transcription against the user's active OpenAI-compatible (`/audio/transcriptions`) or Gemini (`inlineData`) endpoint, with optional on-device dictation fallback and full macOS permission descriptions.
- **Dynamic reasoning & agent polish**: Added vendor-declared dynamic reasoning effort/toggle controls across Rust, Apple, and Android; transparent memory status capsules; cross-island overview & links; data-to-island import picker; direct layout editor refinements; and upgraded 18-template / 36-preview offline HTML gallery.
- **Cross-platform accessibility & license compliance**: Added VoiceOver, macOS full-keyboard, Android TalkBack + 48dp targets, `HolmReducedMotion` compliance, and vendored official Mozilla Public License 2.0 text (`packaging/licenses/UniFFI-MPL-2.0.txt`) for bundled UniFFI notices.

### Changed
- Standardized local loopback gateway auto-discovery to generic `Local Gateway` (`local_gateway`, `http://127.0.0.1:3425/v1`) with silent profile migration and loopback-only `"Bearer local"` isolation.
- Hardened CI seed parity checks across all 9 seeds on root, Apple, and Android mirrors.

## [0.6.0] - 2026-12-22

### Added
- IR v1.0 orthogonal styling (`PageArchetype`, `node_style`, 4 morphological theme tokens across 12 themes), `LayoutFrame`, `VisualPlot`, and zero-write Cross-Filter.
- Living primitives: `PebbleJar`, `LiveVector`, `LivingDiorama`, `Moodboard`, and `NativeSketch`.
- Gate-validated Ask-to-Pin mini-widgets (`prepare_pin_mini_widget`), read-only `RoutineInbox` (SQLite v8), local 3-tier cover generator, and multi-island Today Space.

## [0.5.0] - 2026-12-21

### Added
- Built-in local Pi-Style Agent Loop (SQLite v7, 26 tools, zero-network Rust core) with live steering, sandbox previews, and 5-second undo.
- Smart Form Fill (inline text/EXIF-stripped photo extraction), Apple/Android on-device speech recognition, Obsidian bidirectional Markdown sync, and CSV/TSV/JSON/MD data-to-island creation.
- 13-tool zero-network local MCP server (`holm-cli`), direct layout editing, Evolution Story, Theme Packs, `ImagePinboard`, `Filmstrip`, `CompareSlider`, `TactileDial`, and sensory audio engine.

## [0.4.0] - 2026-12-21

### Added
- System-level 1-second entry: macOS `MenuBarExtra` v2, zero-Rust iOS Widgets + App Intents, Android Glance 1.1.1 Widgets + dynamic shortcuts, and cross-platform island reordering.
- 12-theme WCAG AA matrix (24 light/dark palettes) and 9 creative primitives (`HeatmapGrid`, `LiveTimer`, `Timeline`, `CoverShelf`, `KanbanBoard`, `QuadrantBoard`, `StampGrid`, `RandomPicker`, `MediaGallery`).
- Pure-Rust offline quick capture, natural preference memory inbox, 12-template / 24-preview bilingual gallery, Homebrew Cask, F-Droid metadata, and Android R8 release packaging.

## [0.3.0] - 2026-12-20

### Added
- Native Android Jetpack Compose app with UniFFI Kotlin bindings.
- Cross-island Archipelago links, pure-local reminders, Theme Studio, MLX local engine preset, and initial static template gallery.

## [0.2.0] - 2026-12-20

### Added
- Multi-model Shaper resilience, pure-Rust zero-network single-file offline HTML export/import (`holm-html`), and local preference memory.

## [0.1.0] - 2026-12-19

### Added
- Initial synchronous Rust core (`holm-core`) + UniFFI `HolmCore.xcframework`, Swift 6 Apple multiplatform app (macOS 15+ / iOS 18+), 20 native primitives, BYOK Shaper with 4-gate validator and self-healing, Ghost preview, Time Machine rollback, E2EE sync (`holm-sync`), explicit Model Hub (`holm-model-hub`), Golden Eval v2 (`holm-eval`), and 3 seed islands.
