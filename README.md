<div align="center">

<img src="./docs/assets/holm-icon.svg" alt="Holm icon" width="84" height="84" />

# Holm

**Small tools. Made yours. Local-first, AI-malleable native apps for macOS & iOS.**

[![Release](https://img.shields.io/badge/Release-v1.0.0-15584d?style=flat-square)](https://github.com/tony-sha/holm/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/tony-sha/holm/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/tony-sha/holm/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-3B82F6?style=flat-square)](./LICENSE)
[![Platforms](https://img.shields.io/badge/Platforms-macOS%2015%2B%20%C2%B7%20iOS%2018%2B%20%C2%B7%20Android%208%2B-0EA5E9?style=flat-square)](#quick-start)
[![Website](https://img.shields.io/badge/Website-Holm-14B8A6?style=flat-square)](https://tony-sha.github.io/holm/)
[![简体中文](https://img.shields.io/badge/Docs-%E7%AE%80%E4%BD%93%E4%B8%AD%E6%96%87-10B981?style=flat-square)](./README.zh-CN.md)

<p>
  <a href="https://tony-sha.github.io/holm/">
    <img src="./site/assets/og-card.png" alt="Holm — Small tools. Made yours. Local-first, AI-malleable native apps for macOS and iOS built with SwiftUI + Rust, SQLite E2EE, Offline HTML, and Local MCP, showing a Caffeine Tracker island preview." width="880" />
  </a>
</p>

`SwiftUI + Rust · Declarative JSON IR · SQLite E2EE · Offline Single-File HTML · Local MCP Server · BYOK`

[Why True Native](#why-true-native) · [Quick Start](#quick-start) · [Built-in Islands](#built-in-islands) · [Website](https://tony-sha.github.io/holm/) · [Privacy](#privacy) · [Roadmap](#roadmap)

</div>

---

**Holm** (*Old Norse for "small island"*) is a **local-first**, **malleable software** runtime built with **SwiftUI + Rust** for the AI agent era. Instead of forcing you into rigid SaaS templates or embedded WebViews, Holm renders personal tools (**"Islands"**) as true native apps (SwiftUI + Jetpack Compose) backed by **SQLite E2EE** sync, **offline single-file HTML** export/import, a zero-network **local MCP server** (`holm-cli`), and explicit **BYOK** AI shaping over the frozen declarative **IslandSpec IR v1.0** (`ir_version: "1.0"`, backward-compatible with `"0.5"`).

---

## Why True Native

| Capability | Holm (`Rust Core + True SwiftUI/Compose`) | Electron / WebView | React Native / Flutter | Closed No-Code |
| --- | --- | --- | --- | --- |
| **Native Feel & OS Integration** | True SwiftUI & Compose primitives (`ViewNodeKind`), system HIG controls, Apple Keychain, native shortcuts (`⌘J`, `⌘⇧N`, `⌘⇧T`) | DOM / CSS emulation inside a browser shell | JS bridge or custom Skia/Impeller canvas rendering | Web wrapper or proprietary player |
| **Real-Time Agent Malleability** | Live IR patching & creation via 4-gate validator, self-healing, real-data Ghost sandbox preview & lossless Time Machine rollback | Unconstrained runtime HTML/JS mutation risks breaking state | Requires JS bundle / Dart AOT rebuilds for native structural shifts | Locked to vendor components and cloud schemas |
| **Offline Local-First Privacy & BYOK** | SQLite WAL on-device; model requests use your instructions, scoped structure and synthetic examples; credentials use Keychain in Team-signed builds or a restricted local file in ad hoc builds | Often relies on cloud backends or bundled Chromium storage | App-specific; requires manual local DB + privacy isolation | Data & logic hosted on vendor cloud |
| **Cross-Platform Core Reuse** | **100% of core logic** (IR, expressions, SQLite, sync, queries, 4-gate validator, Shaper state machine, HTML codec, CLI/MCP, evals) shared across 12 Rust crates via UniFFI | Shares web bundle, duplicates OS glue | Shares UI layer, frequently duplicates native data/sync bridges | Vendor-controlled runtime |

---

## Quick Start

**v1.0.0 (MIT License):** macOS 15+ on Apple silicon is available as an ad hoc signed DMG (`Holm-1.0.0-macos-arm64.dmg`) alongside an Android preview APK (`Holm-1.0.0-android-preview.apk`) on the [latest GitHub Release](https://github.com/tony-sha/holm/releases/latest) (not Developer ID signed or notarized — verify with `shasum -a 256 -c SHA256SUMS.txt` and review the Gatekeeper notes before launching). The repository includes the multiplatform Xcode project (`apple/Holm.xcodeproj`) for macOS and iOS 18+ plus the native Jetpack Compose Android app (`android/`), alongside Homebrew Cask, F-Droid metadata, and iOS `PrivacyInfo.xcprivacy` / TestFlight packaging readiness. See the [installation guide](./docs/launch/INSTALL.md) or visit the [bilingual website](https://tony-sha.github.io/holm/).

### What's New in v1.0.0

- **Frozen `IslandSpec IR v1.0` Contract (38 Primitives)** — Long-term backward compatibility across `"0.5"` and `"1.0"`, sealed `ViewNodeKind == 38`, 5 page archetypes, orthogonal `node_style`, 4 morphological theme axes across 12 curated themes, and full formal specification in `docs/ir-v1.0-spec.md`.
- **9 Built-in Islands (6 Life Islands + 3 Daily Trackers, EN & ZH)** — `Decision Journal`, `Life Lab`, `Temporary Rule Lab`, `Weekend Handoff`, `Object Afterlife`, and `User Manual of Me`, alongside `Caffeine Tracker`, `Daily Ledger`, and `Habit Pulse`.
- **5 In-Island Capture Primitives & Sortable Lists** — Zero-friction recording inside any island via `QuickActionBar` + inline custom form (`custom_form`), `InlineComposer` (`inline_composer`), zero-data `PromptStarter` (`starter_prompts`), `NaturalDraftCard` (`natural_draft`), slimmed `CompactForm` with auto-managed hidden system fields (`system: true`), and atomic drag-to-reorder `List` (`sortable` + `reorder_records`).
- **BYOK Cloud Voice Transcription & Dynamic Reasoning** — Record in-memory WAV audio and transcribe through your active AI endpoint (`/audio/transcriptions` or Gemini `inlineData`, with optional on-device dictation fallback), plus vendor-declared dynamic reasoning controls, transparent agent memory capsules, cross-island overview & links, data-to-island import, and 13-tool zero-network local MCP/CLI.
- **18-Template / 36-Preview Offline Gallery & Accessibility** — Single-file offline HTML previews with CSP `sha256-` and zero network calls, VoiceOver / macOS full-keyboard / Android TalkBack + 48dp touch targets, and full `HolmReducedMotion` / `rememberHolmReducedMotion()` compliance.
- **Verified Performance & E2EE Reliability** — Release benchmarks under 12 ms for 1,000-record queries and 6-island Today Space aggregation, indexed query plans, 3-device HLC conflict resolution, and zero-leak isolation across all 10 local-only SQLite v6–v8 tables.

### Launch the macOS App Immediately (Zero API Key Required)

> **Offline-ready out of the box:** On first launch against an empty database, Holm automatically installs **all 9 built-in islands** (`Decision Journal`, `Life Lab`, `Temporary Rule Lab`, `Weekend Handoff`, `Object Afterlife`, `User Manual of Me`, `Caffeine Radar`, `Daily Ledger`, `Habit Pulse`) into local SQLite WAL. **No API key is required** to explore, log entries, run live formulas, search, and interact with native SwiftUI views. Only the AI Shaper requires configuring a BYOK provider or local Ollama.

```bash
git clone https://github.com/tony-sha/holm.git
cd holm
# Verify full Xcode, Swift 6 and Rust stable; install missing Apple targets
./scripts/bootstrap-env.sh
# Build core slices and generated bindings before packaging
./scripts/build-xcframework.sh
# Packages build/Holm.app (if missing) and launches it
./scripts/run-macos.sh
```

The local package is **ad hoc signed, not Developer ID signed or notarized**. A source build does not establish Gatekeeper approval for a downloaded binary. The initial build downloads dependencies and compiles Apple targets; no fixed installation time is promised.

Common packaging & launch options:

```bash
# Force a clean repackage and launch (--debug or --release; defaults to release)
./scripts/run-macos.sh --rebuild --debug

# Package build/Holm.app without launching
./scripts/package-macos-app.sh --release
```

Once open, explore all 9 built-in islands in the dual-pane macOS shell (with aligned sidebar actions and a Menu Bar micro-view), press `⌘K` for the command palette, `⌘J` to open the Shaper Inspector, `⌘⇧N` to create a new island with AI, `⌘⇧T` for Time Machine version history, and open **AI Settings** to explicitly select a provider and model (no built-in default model is assumed — supports OpenAI, Anthropic, Gemini, DeepSeek, OpenRouter, or local Ollama / LM Studio / MLX / OpenAI-compatible Local Gateway).

### Build from Source & Run Full Verification

**Prerequisites:**
- **Rust stable** with `rustfmt`, `clippy`, and Apple targets (`aarch64-apple-darwin`, `aarch64-apple-ios`, `aarch64-apple-ios-sim`); `rust-toolchain.toml` tracks stable rather than pinning a numeric compiler version
- **Xcode `16+` / Swift `6`** (macOS `15.0+` and iOS `18.0+` SDKs)

```bash
# 1. Verify toolchain & install missing Rust Apple targets
./scripts/bootstrap-env.sh

# 2. Build HolmCore.xcframework + UniFFI Swift bindings
./scripts/build-xcframework.sh

# 3. Run the full verification suite (pass --with-xcframework to force rebuild)
./scripts/check.sh
./scripts/check.sh --with-xcframework
```

`./scripts/check.sh` verifies reproducible checks across the entire workspace:
- **Seed parity**: byte-for-byte `diff -u` across `./seeds/`, `./apple/HolmKit/Sources/HolmKit/Resources/Seeds/`, and `./android/app/src/main/assets/seeds/` (**9 built-in islands**)
- **Rust lints & tests**: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` across **12 crates** (including `holm-sync`, `holm-html`, `holm-cli`, and `holm-eval`), covering **10 deterministic eval cases** ([`./evals/core_deterministic_cases.json`](./evals/core_deterministic_cases.json)) and **20 Golden Eval v2 cases** ([`./evals/golden_cases_v2.json`](./evals/golden_cases_v2.json))
- **Swift 6 strict concurrency**: `swift test --package-path apple -Xswiftc -warnings-as-errors`, including live Swift ↔ Rust ↔ SQLite end-to-end tests; use command output for current counts
- **Apple targets & Xcode project**: `HolmMacApp` (macOS 15), `HolmKit` (iOS 18 Simulator), `HolmApp` (iOS 18 Simulator) Swift 6 typecheck, `scripts/gen_xcodeproj.py --check`, and `xcodebuild` for `HolmMac` and `Holm` (iOS Simulator)

---

## Built-in Islands

Holm ships with **9 complete built-in islands** in [`./seeds/`](./seeds/) — 6 life islands built on `IR v1.0` plus 3 classic daily trackers — exercising two-tier expressions, 5 in-island capture primitives, sortable lists, cross-query aggregations, and declarative actions:

| Island | Group | Source | What It Demonstrates |
| --- | --- | --- | --- |
| **Life Lab** | Life Island | [`seeds/life_lab.json`](./seeds/life_lab.json) | 14-day experiment log with `VisualPlot` comfort bands, tactile dial, and quick-capture bar. |
| **Weekend Handoff** | Life Island | [`seeds/weekend_handoff.json`](./seeds/weekend_handoff.json) | Pinned pet/home taboos, 3-column Kanban board, sortable checklist, and offline single-file handoff card. |
| **Decision Journal** | Life Island | [`seeds/decision_journal.json`](./seeds/decision_journal.json) | Certainty × impact quadrant, `CompareSlider` expectation vs. reality review, and 2-week check-in routine. |
| **Object Afterlife** | Life Island | [`seeds/object_afterlife.json`](./seeds/object_afterlife.json) | Care & rehoming archive for cherished objects with portable offline handoff cards (zero private attachment IDs). |
| **Temporary Rule Lab** | Life Island | [`seeds/temp_rule_lab.json`](./seeds/temp_rule_lab.json) | 14-day slow-ritual stamp grid and explicit Keep / Adjust / Drop verdict workflow. |
| **User Manual of Me** | Life Island | [`seeds/user_manual.json`](./seeds/user_manual.json) | Perspective switcher, drag-to-reorder preference cards, and explicit user-confirmed memory inbox. |
| **Caffeine Tracker** | Daily Tracker | [`seeds/caffeine_tracker.json`](./seeds/caffeine_tracker.json) | Live half-life decay (`hours_since`), 50mg sleep-safe threshold curve, 7-day trend chart, and inline quick-add chips + custom form. |
| **Daily Ledger** | Daily Tracker | [`seeds/daily_ledger.json`](./seeds/daily_ledger.json) | Relative month paging (`state.month_offset`, `in_month`), 120ms debounced `SearchBar`, budget orb, category shares, and strict amount validation. |
| **Habit Pulse** | Daily Tracker | [`seeds/habit_pulse.json`](./seeds/habit_pulse.json) | Calendar-aware `streak(checked_at)`, mineral `PebbleJar`, stopwatch check-in, one-tap toggle via `branch` actions, and 7-day trend chart. |

### Real-Time Shaping Loop

Every modification—whether creating a brand-new island (`⌘⇧N`) or targeting a specific card/node (`⌘J`)—follows a safe, deterministic loop:

1. **True Point-to-Edit & IoC Step Loop**: Full-tree hit testing with breadcrumb ascent lets you select any card or nested node directly before opening Shaper (`⌘J`). Swift's `async/await` (`URLSession`) drives Rust's synchronous `begin_shape` / `step_shape` / `refine_shape` state machine (`NeedLlm` / `ReadyForPreview`).
2. **Deterministic Repair, 4-Gate Validation & Self-Healing**: Safe deterministic normalization/repair rules run before validation. Every candidate IR then passes 4 deterministic gates before previewing. **Gate 3** executes a page-level `rusqlite::backup::Backup` shadow dry-run in `:memory:` and redacts raw values in diagnostics. Each shaping round permits **6 attempts total** (the initial attempt plus up to **5 self-heal retries**).
3. **Real-Data Ghost Sandbox Preview**: `GhostPreviewBanner` renders the candidate revision against your real local SQLite data so you can inspect the exact result and diff summary before choosing **Apply** or **Discard**.
4. **Time Machine Lossless Rollback (`⌘⇧T`)**: Every evolution writes an immutable record to `revisions`. Rolling back validates **Gate 2 + Gate 3** against live records before moving `head_rev_id`—never deleting a single row of `records`—alongside a Day-1 full JSON export.

The [website walkthrough](./site/README.md#reproduce-the-native-media) uses real HolmKit view captures with synthetic SQLite records and scripted model output. The app includes a no-key scripted shaping demo; free-form shaping needs a configured model. Current app labels include Chinese.

---

## Architecture

```mermaid
flowchart LR
    Shell["Thin Native Shells\nSwiftUI (iOS 18+ / macOS 15+) · Jetpack Compose (Preview)"]
    FFI["UniFFI Flat Arena\nHolmEngine · FlatResolvedNode · snapshot_seq"]
    Core["holm-core (12 Synchronous Rust Crates)\nholm-ir · holm-expr · holm-runtime · holm-validator · holm-sync · holm-html · holm-cli · holm-eval"]
    Store["Local Storage & Shaper Loop\nSQLite WAL (Backup) · Step-Loop BYOK Shaper"]

    Shell -- "Actions & 120ms Debounced State" --> FFI
    FFI -- "Flat Arena Snapshot" --> Shell
    FFI <--> Core
    Core <--> Store
    Shell <-- "IoC BYOK (Keychain + URLSession)" --> Store
```

<details>
<summary>Repository Structure (12 Rust Crates + Apple Multiplatform Package & Xcode Project)</summary>

```text
holm/
├── LICENSE                           # MIT License (Copyright (c) 2026 tony-sha)
├── rust-toolchain.toml               # Tracks stable Rust toolchain and Apple targets
├── Cargo.toml                        # Rust workspace (12 crates, MIT license)
├── crates/
│   ├── holm-ir/                      # IR v1.0 (38 frozen ViewNodeKind primitives), HolmValue, Patch & Diff
│   ├── holm-expr/                    # Two-tier expression sandbox, streak/month fns, RefreshPolicy
│   ├── holm-storage/                 # SQLite WAL, Hybrid JSONB, field_hlcs_json, oplog, Backup & JSON export
│   ├── holm-sync/                    # Pure synchronous zero-knowledge E2EE sync engine (XChaCha20-Poly1305, BIP-39)
│   ├── holm-runtime/                 # 5-stage Query DAG pipeline, flat ResolvedArena & Action executor
│   ├── holm-validator/               # 4 deterministic validation gates + redacted DiagnosticError
│   ├── holm-agent-bridge/            # IR pruning, deterministic repair, synthetic mocks, Step Loop & Eval runner
│   ├── holm-model-hub/               # Explicit model selection, provider presets, codecs and diagnostics
│   ├── holm-html/                    # Pure-Rust zero-network single-file offline HTML codec (export/import)
│   ├── holm-cli/                     # Zero-network CLI + stdio MCP Server
│   ├── holm-ffi/                     # Mozilla UniFFI flat boundary (HolmEngine) & built-in uniffi-bindgen
│   └── holm-eval/                    # Offline-first Golden Eval v2 harness & multi-model runner (zero tokio)
├── apple/
│   ├── Package.swift                 # Swift 6 Package (HolmCoreBinary, HolmCoreFFI, HolmKit, HolmMacApp, HolmSiteCapture)
│   ├── Holm.xcodeproj/               # Checked-in macOS/iOS Xcode project (generated via scripts/gen_xcodeproj.py)
│   ├── Config/                       # Shared Base.xcconfig & gitignored LocalSigning.xcconfig example
│   ├── HolmKit/
│   │   ├── Sources/HolmCoreFFI/      # Generated UniFFI Swift bindings
│   │   ├── Sources/HolmKit/          # Bridge, State, Primitives, DesignSystem, Shaper, ModelHub, Sync, Resources/Seeds
│   │   └── Tests/HolmKitTests/       # Swift 6 strict-concurrency & live SQLite E2E tests
│   ├── HolmApp/                      # Multiplatform SwiftUI shell (Shared / iOS / macOS / Resources)
│   ├── HolmMacAppTests/              # macOS sidebar & desktop shell navigation tests
│   └── Frameworks/                   # gitignored: HolmCore.xcframework
├── android/                          # Native Jetpack Compose Android app, Glance widgets & UniFFI Kotlin bindings
├── packaging/                        # Homebrew Cask, iOS TestFlight export template & vendored UniFFI MPL-2.0 text
├── fastlane/                         # F-Droid / IzzyOnDroid bilingual Android store metadata & changelogs
├── seeds/                            # 9 built-in islands (6 life islands + 3 classic daily trackers)
├── evals/                            # 10 deterministic cases + 20 Golden Eval v2 cases + reports
├── site/                             # Bilingual static launch site source (English `/` + Chinese `/zh/`)
├── scripts/                          # bootstrap, build-xcframework, gen_xcodeproj, package-macos-app/dmg, check
├── docs/                             # Architecture designs, launch docs, and validation snapshots
├── .github/                          # Issue templates & CI workflow (site + Rust/seeds)
├── CONTRIBUTING.md                   # Local setup, conventions, and PR checklist
└── SECURITY.md                       # Privacy boundaries, Keychain isolation & vulnerability reporting
```

</details>

---

## Privacy

Holm treats local privacy as an architectural invariant, not a policy toggle. See [`SECURITY.md`](./SECURITY.md) for full details:

- **Zero Telemetry**: No analytics SDKs, crash trackers, or background beacons.
- **Record Rows Stay Local**: External BYOK requests receive your instruction/history, pruned local IR slices, `SchemaSpec`, and up to **3 locally synthesized mock records** (`MAX_SYNTHETIC_SAMPLES = 3`). Gate 3 sanitizes SQLite and expression errors before repair prompts are constructed. Anything you paste into your instruction is included in the request.
- **Signing-Dependent Credential Storage**: `PlatformSecretStore` uses Apple Keychain in stable Team-signed builds. Ad hoc / unsigned macOS builds use plaintext `~/Library/Application Support/Holm/secrets.json` with mode `0600` in a `0700` directory. Credentials are kept out of SQLite and `UserDefaults`; this file backend is not encrypted Keychain storage. Local Ollama (`http://localhost:11434/v1`) can avoid remote model calls.
- **Local-First Storage & Zero-Knowledge E2EE Sync**: Data lives in SQLite WAL (`~/Library/Application Support/Holm/holm.sqlite` on macOS). The `holm-sync` engine provides zero-knowledge end-to-end encrypted incremental sync (XChaCha20-Poly1305, BIP-39 recovery key, field-level HLCs, and append-only `oplog`) over user-chosen folder (`iCloud Drive` / local folder), WebDAV, or S3-compatible transports. Sync is strictly opt-in; no Holm cloud backend exists.
- **Declarative Execution**: Statically compiled native code drives declarative JSON IR—no `eval()`, no WebViews, no dynamic code loading. This is not a claim of App Store acceptance.

---

## Roadmap

- **Phase 0 — Rust Core & Apple Dual-Platform Foundation** *(Implemented)*
  - Synchronous `holm-core` engine + UniFFI `HolmCore.xcframework`
  - Swift 6 `HolmKit` & `HolmApp` (iOS 18+ / macOS 15+) with 20 native primitives, BYOK Shaper + 4-gate validator + self-healing, Ghost preview, Time Machine rollback, JSON export, 3 seed islands, and 10 deterministic evals
- **Phase 1 — E2EE Sync, Desktop Polish, Explicit Model Hub & Golden Eval v2** *(Implemented)*
  - `holm-sync` zero-knowledge E2EE incremental sync with Folder (iCloud Drive / local), WebDAV, and S3 transports
  - Checked-in multiplatform `apple/Holm.xcodeproj` (macOS + iOS 18+, zero `xcodegen` dependency)
  - Explicit model selection with no built-in default model (`holm-model-hub`), dual-pane macOS shell, aligned sidebar actions, Menu Bar micro-view, and `⌘K` command palette
  - True Point-to-Edit with breadcrumb ascent, deterministic IR normalization/repair, `holm-eval` crate, and 20-case Golden Eval v2 suite
- **v0.2.0 — Multi-Model Shaper Resilience, Portability & Local AI Memory**
- **v0.3.0 — Android (Compose), Cross-Island Archipelago, Local Reminders, Theme Studio & Gallery** *(Released)*
- **v0.4.0 — 1-Second System Entry, 12 Themes, 9 Creative Primitives, Offline Quick Capture & Natural Memory** *(Released)*
  - **System-level entry & island reordering**: macOS `MenuBarExtra` v2 (opt-in global hotkey), zero-Rust iOS Widgets + App Intents/Shortcuts, Android Glance 1.1.1 Widgets + dynamic shortcuts, and custom island reordering across all three platforms
  - **12-theme matrix & 9 creative primitives**: 24 WCAG AA light/dark palettes across SwiftUI, Compose, and offline HTML; `HeatmapGrid` (365-day year switching), `LiveTimer`, `Timeline`, `CoverShelf`, `KanbanBoard`, `QuadrantBoard`, `StampGrid`, `RandomPicker`, and local-only `MediaGallery`
  - **Zero-key offline quick capture & natural preference memory**: Pure-Rust natural-language quick capture with explicit-click AI parse fallback, plus natural-language memory entry and auto-discovery inbox (zero `key_slug` forms)
  - **12-template bilingual gallery & distribution prep**: 24 prebuilt EN/ZH offline HTML previews, conditional Developer ID signing/notarization, Homebrew Cask, F-Droid metadata, iOS `PrivacyInfo.xcprivacy`, Android R8 release build, and `THIRD_PARTY_LICENSES.md`
- **v0.5.0 — Built-in Pi-Style Agent Loop, Smart Form Fill, Obsidian Sync, Local MCP & Tactile Media** *(Released)*
  - **Pi-Style Agent Loop & cross-island Q&A**: Zero-Node, zero-network-in-core local loop (`SQLite v7` + 26 tools) with live steering, theme/layout sandbox previews, 5s undo, and drawer handoff
  - **Smart Form Fill & on-device voice**: Inline text/photo form fill, EXIF stripping, quick-adjustment chips, undo, and Apple/Android on-device speech recognition
  - **Obsidian bidirectional sync & 10-second island creation**: Safe Markdown/Obsidian sync and CSV/TSV/JSON/MD schema inference into validated native islands
  - **13-tool zero-network MCP & direct layout editing**: Standalone `holm-cli` MCP server with per-island permission locks, Evolution Story, Theme Packs, `ImagePinboard`/`Filmstrip`/`CompareSlider`, 3× lightbox, `TactileDial`, and sensory audio engine
- **v0.6.0 — IR v1.0 Visual System (38 Primitives), Living Primitives, Ask-to-Pin, Read-Only Routines & Today Space** *(Released)*
  - **IR v1.0 orthogonal styling & 38 primitives**: Page archetypes, `node_style` modifiers, 4 morphological theme tokens across 12 themes, `LayoutFrame` (`bento_grid`/`tabs`/`carousel`/`view_lens`), `VisualPlot` (7 marks + annotations + bands), and zero-write Cross-Filter across SwiftUI, Compose, and offline HTML
  - **Physics PebbleJar, LiveVector, LivingDiorama, Moodboard & NativeSketch**: Deterministic 2D physics settlement, live data-bound vector presets, clock/rule ecosystems, draggable Polaroid boards, and metadata-free transparent PNG sketches
  - **Ask-to-Pin mini-widgets, read-only routines & Today Space**: Rust Gate 1–4 validated `prepare_pin_mini_widget`, SQLite v8 hard-isolated read-only `RoutineInbox` with deduplicated reminders, 3-tier local cover generator, and multi-island Today Space
- **v1.0.0 — Frozen IR v1.0 Contract, 9 Built-in Islands, 18-Template Gallery & Cross-Platform Accessibility** *(Current)*
  - **IR v1.0 freeze & reliability**: Spec lock (`docs/ir-v1.0-spec.md`), golden compatibility tests across v0.5 and v1.0 starter islands, null-safe math expressions, real `VisualPlot` data/band/reference-line FFI wiring, performance/index/E2EE stress suites
  - **9 built-in islands & 18-template / 36-preview gallery**: `decision_journal`, `life_lab`, `temp_rule_lab`, `weekend_handoff`, `object_afterlife`, `user_manual`, `caffeine_tracker`, `daily_ledger`, and `habit_pulse`, with unified bilingual labels, light editorial paper themes, and offline HTML previews
  - **Cross-platform accessibility & honest packaging**: Apple VoiceOver/keyboard and Android TalkBack/48dp coverage, ad hoc signed macOS DMG (`Holm-1.0.0-macos-arm64.dmg`), and Android preview APK (`Holm-1.0.0-android-preview.apk`). Notarized public binaries, Intel Mac packaging, and a community template hub remain future work.

---

## Contributing & Documentation

Contributions are welcome! Read [`CONTRIBUTING.md`](./CONTRIBUTING.md) before opening a pull request, or explore:

- [CHANGELOG](./CHANGELOG.md) & [IR v1.0 Formal Specification](./docs/ir-v1.0-spec.md)
- [Phase 1 Engineering Design Specification (Chinese)](./docs/phase-1-design.md)
- [Security & Privacy Policy](./SECURITY.md)
- [Bug Report](./.github/ISSUE_TEMPLATE/bug_report.yml) & [Feature / Island Template Request](./.github/ISSUE_TEMPLATE/feature_request.yml)
- [Built-in Seed Islands](./seeds/), [Deterministic Evals](./evals/core_deterministic_cases.json) & [Golden Eval v2](./evals/golden_cases_v2.json)
- **License**: [MIT License](./LICENSE) — Copyright (c) 2026 tony-sha
