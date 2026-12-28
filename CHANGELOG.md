# Changelog

All notable changes to Holm are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.4.0] - 2026-12-28

### Added
- **Smart defaults for `request_human_decision` (`preset` + `choice_cards.swatches`)**: Added 4 optional top-level `preset` profiles (`compare_options`, `visual_qa`, `blast_radius_gate`, `architecture_brief`) with domain-tailored default action buttons (explicit `actions` always win) and localized header eyebrow badges, plus native hex color `swatches` (`0..=6` strict `#RGB`/`#RRGGBB` validated in Rust) and deterministic `#RRGGBB` auto-extraction from card text when `swatches` is omitted. Upgraded the `request_human_decision` MCP tool description to guide caller agents toward visual presets and rich sections. Kept `ViewNodeKind` locked at `44` primitives.
- **Zero-key CLI ergonomics (`holm demo`, `holm setup claude-code`)**: Added `holm demo [--db <path>] [--timeout-sec <n>] [--dry-run]` to showcase a rich `compare_options` decision panel locally, and read-only-by-default `holm setup claude-code [--apply] [--with-hook] [--config-path <path>]` (atomic merge of `mcpServers.holm` only; refuses invalid JSON, `.npmrc`, and `.pi/` paths). Updated `packages/holm-mcp/bin/holm-mcp.mjs` to pass `demo` and `setup` straight through to `holm`.
- **Additive Recent Decisions history (`list_recent_mcp_panel_requests`)**: Added read-only resolved panel history across `holm-storage`, `holm-ffi` (`FfiMcpPanelHistoryItem`), regenerated Swift/Kotlin UniFFI bindings, and Swift `HolmEngineClient`/`LiveHolmEngineClient`, powering the new macOS **Recent Decisions** desk.
- **macOS progressive-disclosure shell & First-Minute Welcome Card**: Hide unconfigured BYOK model/TalkBar/`Shape` front-stage clutter on macOS by default (`ModelHubStore.hasAnyConfiguredModelProfile`, `builtInAIFrontStageEnabled`, `showsBuiltInAIChrome`), keeping all Built-in AI tools intact under Settings (and auto-revealed when any model is configured; iOS untouched). Added the dismissible **Agent Shell Ready** `McpQuickstartWelcomeCard` with 1-click CLI copy pills and an in-process `"Try a Live Panel"` preview that echoes returned structured JSON without writing to SQLite.

### Fixed
- **`onOpenIsland` window activation**: Clicking "Open Island" from a `.nonactivatingPanel` decision panel now activates and brings the macOS main window to the front.
- **CLI help copy**: Updated stale `"41-primitive guide"` text in `holm-cli` to `"44-primitive guide"`.

## [1.3.1] - 2026-12-28

### Fixed
- **Non-focus-stealing floating MCP decision panel (`McpDecisionPanelController`)**: Added `.nonactivatingPanel` to `NSPanel.styleMask`, enabled `becomesKeyOnlyIfNeeded = true`, and switched passive new-request arrival from `NSApplication.shared.activate()` + `makeKeyAndOrderFront(nil)` to `orderFrontRegardless()` so incoming `request_human_decision` panels float visibly above the active Space and full-screen windows without stealing keyboard focus from your terminal or editor. Intentional activation on "Open Island" remains preserved. Added `McpDecisionPanelFocusTests` regression coverage.

## [1.3.0] - 2026-12-27

### Added
- **3 Universal Agent Command & Verification Primitives (`IR v1.2`, `41 → 44` native primitives)**:
  - **`artifact_canvas` (`HolmArtifactCanvasView`)**: 2D visual artifact verification canvas supporting `single`, `compare` (Before/After scrubber), and `gallery` modes, up to 12 outcome `checks` (`pass`/`fail`/`warn`/`pending`), security-hardened local image loading (`HolmSafeLocalImageLoader`), and click-to-pin spatial annotations (`target_type: "point"` with normalized `0..1` `x`/`y` coordinates and notes).
  - **`node_graph` (`HolmNodeGraphView`)**: Universal declarative node-edge topology (`dag`/`state`/`layers`, `lr`/`tb`) with deterministic Kahn layering, cycle-safe fallback, status badges, interactive node selection, and inline node notes (`target_type: "node"`).
  - **`interval_track` (`HolmIntervalTrackView`)**: Hierarchical time/cost/swimlane interval track (`waterfall`/`swimlane`/`gantt`) with collapsible parent spans, duration/metric badges, inline span inspector, and span flagging/notes (`target_type: "span"`).
- **MCP `choice_cards` with Default Built-in Custom Idea Card (`allow_custom: true`)**: Added structured tradeoff comparison cards (`single`/`multi`, pros/cons/metrics/risk/recommended/reversible) inside `request_human_decision` with an automatic `"Other / My own idea"` inline card (`target_id: "__custom__"`, customizable via `custom_label` and `custom_placeholder`).
- **Unified Bidirectional MCP Feedback Envelope (`selections` + `annotations`)**: Extended `request_human_decision` to support all 8 section kinds (`kv`, `code_diff`, `log_stream`, `json_tree`, `artifact_canvas`, `node_graph`, `interval_track`, `choice_cards`) inside a resizable **`880×760`** floating macOS SwiftUI panel, returning structured `selections` (`Record<section_id, string[]>`) and bounded `annotations` (`point` | `node` | `span` | `line` | `item`).
- **Showcase media & refreshed `og-card.png`**: Added `site/assets/loop-command-primitives.webp` (`1280×720`, 12s, `< 450 KB`), refreshed `site/assets/og-card.png` (`1280×640`), updated `skills/holm-mcp/SKILL.md` with full command-primitive and feedback-envelope guidance, and updated bilingual README & site for `v1.3.0` / `IR v1.2` / `44` primitives.

### Fixed
- **Item annotation clearing (`McpDecisionPanelCoordinator`)**: Fixed `upsertItemAnnotation` so clearing a non-custom item annotation removes the exact matching `(sectionId, targetType == "item", targetId)` entry instead of always calling `removeCustomChoiceAnnotation`.
- **Exhaustive `local_image_path` stripping & compare-label alignment**: Hardened A2UI/MCP `local_image_path` sanitization across boxed nodes and aligned Before/After labels on `ArtifactCanvas`.

## [1.2.1] - 2026-12-27

### Changed
- **Coding-Agent default prompt copy alignment**: Aligned default placeholder and starter prompt copy across Apple workspace surfaces (`AgentTalkBarView`, `HolmAgentSession`, `RoutineInboxView`, `SmartFormFillBar`, `CommandPaletteView`, `QuickCaptureModels`, `ShaperOverlayView`, and `Localizable.xcstrings`) with Coding-Agent workflows.
- **Documentation**: Added the TensorBlock MCP Index badge to `README.md` and `README.zh-CN.md` (#1).

### Fixed
- **Split Diff right-pane context line numbers (`HolmCodeDiffView`)**: Fixed Split diff rendering so right-pane context lines display accurate `newLine` numbers instead of old-file line numbers, backed by regression tests in `Item154DevPrimitivesCraftTests`.

## [1.2.0] - 2026-12-27

### Added
- **3 Developer Primitives (`IR v1.1`, `38 → 41` native primitives)**:
  - **`code_diff` (`HolmCodeDiffView`)**: Unified and side-by-side Split diff viewer with dual line numbers, `+N` / `-M` pill badges, lightweight single-pass syntax highlighting (Rust, Swift, TypeScript, JavaScript, Python, SQL, Bash, JSON, YAML, TOML, Markdown, HTML, CSS), bounded LCS diff computation, and one-click Copy Diff.
  - **`log_stream` (`HolmLogStreamView`)**: Collapsible `::group::` log sections, interactive `All` / `Info` / `Warn` / `Error` filter pills, expandable detail rows, and one-click Copy Logs.
  - **`json_tree` (`HolmJsonTreeView`)**: Interactive disclosure tree respecting `initial_expand_depth`, live key/value filter, Expand/Collapse All, Copy JSON, and right-click Copy Path / Copy Value.
- **Inline Developer Primitives in Floating MCP Decision Panels**: Extended `request_human_decision` `sections[]` additively (`kind: "code_diff" | "log_stream" | "json_tree"`, optional `items`, 24 KiB per-section text cap) and A2UI lowering (`render_a2ui_island`) so coding agents can present live code diffs, log traces, and JSON trees directly inside floating macOS SwiftUI panels and persistent workspaces.
- **Nordic Deep Pine Green + Warm Porcelain Brand Palette**: Added `pine` (`#15584D` light / `#4FB89C` dark) and `slate` (`#3E544E` / `#8FA6A0`) curated accents across all 6 Rust/Swift/Kotlin whitelists, Warm Porcelain (`#F6F7F2`) / Deep Forest Slate (`#111513`) surfaces, `AccentColor.colorset`, root SwiftPM `.tint`, `ArenaRootView` auto-theming, and synchronized offline HTML `.theme-native` tokens (including 36 regenerated offline gallery previews).
- **Dedicated Developer Primitives showcase media & refreshed `og-card.png`**: Added `site/assets/loop-dev-primitives.webp`, regenerated `site/assets/og-card.png` (`1280×640`), and re-captured EN/ZH bidirectional MCP and Ghost/Time Machine loops in the Nordic Pine v1.2.0 UI.

### Changed
- **Hover-clean row actions**: Replaced always-visible stacked blue `[✏️]` / `[🗑️]` square buttons in `HolmIconButtonView`, `HolmRecordRowView`, and `compat_item114` row clusters (`HolmHoverActionClusterView`) with macOS hover-revealed borderless trailing ghost icons + right-click `.contextMenu`, and iOS trailing `⋯` menus.
- **Starter workspaces showcase Developer Primitives**: Upgraded `agent_approvals.json` (`native` · `pine`, wired with `CodeDiff` + `JsonTree`), `eval_cockpit.json` (`native` · `pine`, wired with `LogStream`), `agent_task_inbox.json` (`bento_glass` · `pine`), and `local_knowledge_cards.json` (`editorial_paper` · `slate`) across all 3 seed mirrors, `SeedLocalizationOverlay`, and `skills/holm-mcp/SKILL.md`.
- Updated `get_ir_guide` to report `IR v1.1` (`41` primitives) while keeping full backward compatibility with `"0.5"` and `"1.0"` IR documents; Android remains on the frozen `v1.0.0` preview baseline with additive UniFFI bindings and compile-safe stubs.

### Fixed
- **Ghost Sandbox Preview text bleed (`GhostPreviewBanner` & `IslandDetailContainer`)**: Elevated frosted bar over an opaque Warm Porcelain footer tray with `.clipped()` scroll pane eliminates underlying list/diff text bleeding behind preview controls.
- **Time Machine duplicate `v1`/`v1`, mixed locale & dead bottom void (`TimeMachineView`)**: Switched to monotonic display versions (`v2` Current / `v1`), full EN/ZH localization with zero `"HEAD"` jargon and explicit locale date formatting, and compact adaptive sheet height.

## [1.1.1] - 2026-12-27

### Added
- **4 default Coding-Agent starter workspaces (`IR v1.0`, Gate 1–4 validated)**: Fresh Apple installs now open directly into `Agent Approvals`, `Eval Cockpit`, `Agent Task Inbox` (dynamic 3-lane Kanban + 6-dot `SortableList` + `NaturalDraftCard`), and `Local Knowledge Cards` (live `SearchBar` + MicroAtoms timeline + offline `ui://` HTML), mirrored across `seeds/`, Apple, and Android with bidirectional EN ↔ ZH `SeedLocalizationOverlay` support. All 9 legacy life/classic seed JSONs and the 18-template gallery remain intact on disk for zero disruption to existing users.
- **Zero-dependency `holm-mcp` npm launcher (`packages/holm-mcp/`) & OIDC publishing workflows**: Connects Claude Code, Codex, Cursor, and Claude Desktop via `npx -y holm-mcp` (defaults to `holm mcp --allow-ui`, supports `--read-only`, zero shell invocation) with standard `packages[]` entry in `server.json` (`io.github.tony-sha/holm`) and cosign-verified `.github/workflows/publish-{npm,mcp-registry}.yml`.
- **Proactive agent skill (`skills/holm-mcp/SKILL.md`) & `.claude-plugin/` manifests**: Enables `npx skills add tony-sha/holm` and Claude Code native plugin discovery with explicit guidance for `request_human_decision`, `render_a2ui_island`, workspace record tools, and `ui://` resources.
- **Chinese bidirectional MCP hero loop (`site/assets/loop-01-mcp-bidirectional-panel-zh.webp`)**: Paired with the English bidirectional loop in the primary Hero C-position across `README.md`, `README.zh-CN.md`, and the bilingual static site.

### Changed
- Unified all Homebrew Cask install references to `brew install --cask tony-sha/tap/holm` and updated `scripts/render-homebrew-cask.py` `desc` to `"Native A2UI & MCP UI shell for Claude Code & Codex"`.
- Promoted the bidirectional MCP decision panel loop to first-screen Hero and moved the 15-second A2UI / Ghost Sandbox Preview / Time Machine loop to the second screen (`#how-it-works` Tab 1 on the site).
- Expanded 3-way seed parity checks in CI and `scripts/check.sh` from 9 to 13 seeds and updated `scripts/smoke-macos-install.py` to expect 4 first-launch starter workspaces.

## [1.1.0] - 2026-12-27

### Added
- **Bidirectional macOS native MCP decision panels (`request_human_decision`, `--allow-ui`)**: External AI coding assistants (Claude Code, Codex, Cursor, Claude Desktop) can request structured human approvals, typed parameter forms, and choice confirmations rendered inside a native floating macOS panel, with pure-`std` stdin cancellation (`notifications/cancelled`), EOF cleanup, race-safe timeout handling, FIFO queuing, and redacted local audit logs.
- **SQLite v9 local-only panel mailbox (`mcp_panel_requests`) & content change watermark**: Zero `oplog` / sync pollution, atomic single-resolve anti-replay, payload/response/queue bounds, and watermark-gated `ExternalDbChangeWatcher` reload filtering so local panel traffic never causes spurious island reloads or sync wakes.
- **Lightweight A2UI (v0.8 / v0.9 / v1.0) deterministic Rust adapter & `render_a2ui_island`**: Zero-network translator inside `holm-ir` preserving the frozen 38-variant `IR v1.0` contract, with cycle/depth/size DoS guards, lowering to both ephemeral native decision panels and Gate 1–4 validated persistent islands (`dry_run` default, `--allow-shape` creation with validated initial rows and `(1,0,0)` read-only permission lock).
- **MCP Apps `ui://` resources (`resources/list`, `resources/read`)**: Serves zero-network offline island HTML (`text/html;profile=mcp-app`) in fail-closed synthetic-data mode by default (`FullArchive` only with `--allow-archive-export`), guarded by a 1 MiB resource cap, with progressive `_meta.ui` tool annotations.
- **Bundled `holm` CLI in `Holm.app` & Homebrew Cask**: `Holm.app/Contents/Helpers/holm` ships path-scrubbed and signed inside the macOS app bundle, exposed automatically via Homebrew Cask `binary` stanza and prioritized by macOS External Assistants settings for out-of-the-box MCP config snippets.
- **Official MCP Registry `server.json`**: Added schema-validated `io.github.tony-sha/holm` (`2025-12-11/server.schema.json`) manifest at repo root.

### Changed
- Updated `holm-cli` help text and `get_ir_guide` from legacy `IR v0.5 (33 primitives)` to `IR v1.0 (38 primitives)`.
- Updated macOS External Assistants settings to include `--allow-ui` in generated client snippets and friendly labels for `request_human_decision` and `render_a2ui_island`.
- Android remains frozen at `v1.0.0` (only additive UniFFI Kotlin bindings regenerated with zero regression).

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
