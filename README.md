<div align="center">

<img src="./docs/assets/holm-icon.svg" alt="Holm icon" width="84" height="84" />

# Holm

**Native A2UI & MCP UI Shell for Claude Code & Codex — local-first, Apple-first (macOS 15+ & iOS 18+).**

[![Release](https://img.shields.io/badge/Release-v1.4.0-15584d?style=flat-square)](https://github.com/tony-sha/holm/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/tony-sha/holm/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/tony-sha/holm/actions/workflows/ci.yml)
[![Platforms](https://img.shields.io/badge/Platforms-macOS%2015%2B%20%C2%B7%20iOS%2018%2B-0EA5E9?style=flat-square)](#quick-connect)
[![MCP](https://img.shields.io/badge/MCP-15%20Tools%20%2B%20ui%3A%2F%2F%20Apps-14B8A6?style=flat-square)](#agent--native-ui--human--agent)
[![IR v1.2](https://img.shields.io/badge/IR%20v1.2-44%20Native%20Primitives-15584d?style=flat-square)](./docs/ir-v1.0-spec.md)
[![License: MIT](https://img.shields.io/badge/License-MIT-3B82F6?style=flat-square)](./LICENSE)
[![Website](https://img.shields.io/badge/Website-Holm-14B8A6?style=flat-square)](https://tony-sha.github.io/holm/)
[![简体中文](https://img.shields.io/badge/Docs-%E7%AE%80%E4%BD%93%E4%B8%AD%E6%96%87-10B981?style=flat-square)](./README.zh-CN.md)

<p>
  <a href="https://tony-sha.github.io/holm/">
    <img src="./site/assets/loop-01-mcp-bidirectional-panel.webp" alt="Holm v1.4.0 native Agent Shell and non-activating MCP decision panel loop: light and dark zero-API-key macOS shell with Agent Shell Ready Welcome Card, Compare Options swatch/auto-hex panel (single Cancel Esc, Confirm Selection, Revise Options), returned structured JSON, and local Recent Decisions desk." width="880" />
  </a>
</p>

*Zero-API-key macOS shell (`Agent Shell Ready`) → non-activating Nordic Pine decision panel with swatches, auto-hex & presets → structured JSON return & local `Recent Decisions` desk.*

`SwiftUI + Rust · 44 Native Primitives (ArtifactCanvas · NodeGraph · IntervalTrack · CodeDiff · LogStream · JsonTree) · 15-Tool Local MCP + ui:// Apps · A2UI v0.8/0.9/1.0 · SQLite v9 E2EE · Offline Single-File HTML`

[Quick Connect](#quick-connect) · [Command Primitives](#command--verification-primitives) · [Developer Primitives](#developer-primitives) · [Agent → Native UI → Human → Agent](#agent--native-ui--human--agent) · [4 Coding-Agent Workspaces](#4-coding-agent-workspaces) · [Why True Native](#why-true-native) · [Built-in Workspaces](#built-in-starter-workspaces) · [Privacy](#privacy) · [Roadmap](#roadmap)

</div>

[![Indexed on TensorBlock MCP Index](https://mcp-index.tensorblock.co/v1/servers/github-tony-sha-holm-d664e7e5/badge.svg)](https://www.tensorblock.co/mcp/servers/github-tony-sha-holm-d664e7e5)
[![Glama maintenance B](https://glama.ai/mcp/servers/tony-sha/holm/badges/score.svg)](https://glama.ai/mcp/servers/tony-sha/holm)
[![Official MCP Registry · io.github.tony-sha/holm](https://img.shields.io/badge/Official_MCP_Registry-io.github.tony--sha%2Fholm-15584d?style=flat-square)](https://registry.modelcontextprotocol.io/v0.1/servers/io.github.tony-sha%2Fholm/versions/latest)


---

**Holm** (*Old Norse for "small island"*) is a **local-first, Apple-first native A2UI & MCP UI shell** built with **SwiftUI + Rust** for AI coding agents (**Claude Code**, **Codex**, **Cursor**, **Claude Desktop**). Instead of cramming visual QA, architecture maps, timing traces, code diffs, or structured approvals into terminal scrollback or disposable WebViews, Holm renders real native SwiftUI panels and persistent workspaces (**"Islands"**) over a zero-network local stdio MCP server (`holm mcp --allow-ui`), a deterministic pure-Rust **A2UI (v0.8 / v0.9 / v1.0)** adapter targeting the **44-primitive IslandSpec IR v1.2** (backward-compatible with IR v1.0 & v1.1), **SQLite v9** WAL storage with optional zero-knowledge **E2EE** sync, and **offline single-file HTML** (`ui://` MCP Apps).

---

## Quick Connect

Install Holm on **Apple silicon macOS 15+** (the app bundle ships the signed `holm` CLI at `/Applications/Holm.app/Contents/Helpers/holm`, exposed automatically via Homebrew Cask):

```bash
# 1. Install Holm.app + bundled `holm` CLI via Homebrew Cask
brew install --cask tony-sha/tap/holm

# 2. Connect Claude Code in one command (zero-dep npm launcher, defaults to `mcp --allow-ui`)
claude mcp add holm -- npx -y holm-mcp

# 3. Optional: install the proactive Holm agent skill (skills.sh / Claude Code plugin)
npx skills add tony-sha/holm

# 4. Try a live native decision panel with zero API keys (or inspect config safely)
holm demo
holm setup claude-code --with-hook
```

Or download `Holm-1.4.0-macos-arm64.dmg` from the [latest GitHub Release](https://github.com/tony-sha/holm/releases/latest) (verify with `shasum -a 256 -c SHA256SUMS.txt`).

> **Honest ad-hoc signing note:** `Holm-1.4.0-macos-arm64.dmg` is **ad-hoc signed, not Developer ID signed or notarized**. Verify `SHA256SUMS.txt`, review the [installation & Gatekeeper guide](./docs/launch/INSTALL.md), and if macOS Gatekeeper quarantines the downloaded app, clear the quarantine attribute before first launch: `xattr -cr /Applications/Holm.app`.

### Codex / Cursor / Claude Desktop MCP Config

The local stdio launcher `npx -y holm-mcp` defaults to `--allow-ui` with record writes disabled. Pass `--read-only` to disable UI, or opt into `--allow-write`, `--allow-shape`, or `--allow-archive-export` explicitly.

For **OpenAI Codex**, add this entry to your user configuration in `~/.codex/config.toml`.

```toml
[mcp_servers.holm]
command = "npx"
args = ["-y", "holm-mcp"]
```

For **Cursor or Claude Desktop**, use this JSON configuration.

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

*(Direct binary path without Node.js also works: `"command": "/Applications/Holm.app/Contents/Helpers/holm", "args": ["mcp", "--allow-ui"]`.)*

- **Apple-first platforms:** **macOS 15+ (Apple silicon)** is the primary `v1.4.0` A2UI & MCP shell; **iOS 18+** ships as a checked-in multiplatform Xcode companion (`apple/Holm.xcodeproj`, developer signing). **Android** (`Holm-1.0.0-android-preview.apk`, Jetpack Compose) remains on the frozen **`v1.0.0`** preview baseline.
- **Zero API key required out of the box:** Opening `Holm.app` against an empty database installs the **4 built-in Coding-Agent workspaces** (`Agent Approvals`, `Eval Cockpit`, `Agent Task Inbox`, `Local Knowledge Cards`) into local SQLite WAL (`~/Library/Application Support/Holm/holm.sqlite`). External MCP panels, A2UI rendering, local formulas, search, and offline HTML work with no built-in model key; only the in-app AI Shaper needs a BYOK provider or local Ollama.

<details>
<summary>Build from Source (Xcode 16+ / Swift 6 + Rust stable) & Full Verification</summary>

**Prerequisites:**
- **Rust stable** with `rustfmt`, `clippy`, and Apple targets (`aarch64-apple-darwin`, `aarch64-apple-ios`, `aarch64-apple-ios-sim`)
- **Xcode `16+` / Swift `6`** (macOS `15.0+` and iOS `18.0+` SDKs)

```bash
git clone https://github.com/tony-sha/holm.git
cd holm
# 1. Verify toolchain & install missing Rust Apple targets
./scripts/bootstrap-env.sh
# 2. Build HolmCore.xcframework + UniFFI Swift bindings
./scripts/build-xcframework.sh
# 3. Package build/Holm.app (including Contents/Helpers/holm) and launch
./scripts/run-macos.sh

# Optional: build standalone CLI binary or run full workspace verification
cargo build --release -p holm-cli --bin holm
./scripts/check.sh
```

Common packaging options:

```bash
# Force a clean repackage and launch (--debug or --release; defaults to release)
./scripts/run-macos.sh --rebuild --debug

# Package build/Holm.app without launching
./scripts/package-macos-app.sh --release
```

`./scripts/check.sh` verifies seed parity across all 13 bundled seeds, `cargo fmt` / `cargo clippy -D warnings` / `cargo test --workspace` across **12 Rust crates** (covering 10 deterministic evals and 20 Golden Eval v2 cases), Swift 6 strict-concurrency tests (`-warnings-as-errors`), `scripts/gen_xcodeproj.py --check`, and `xcodebuild` for `HolmMac` and `Holm` (iOS Simulator).

</details>

---

## Command & Verification Primitives

<div align="center">
<p>
  <img src="./site/assets/loop-command-primitives.webp" alt="Holm v1.3.0 Command & Verification Primitives showcase: ArtifactCanvas click-to-pin Before/After QA, NodeGraph Kahn-layered DAG, IntervalTrack hierarchical waterfall, and choice_cards with built-in Other / My own idea card in Light Warm Porcelain and Dark Deep Forest Slate." width="880" />
</p>
<p><em>3 new IR v1.2 universal primitives (<code>41 → 44</code>) plus MCP <code>choice_cards</code> and unified <code>selections</code> + <code>annotations</code> feedback — rendered natively in Light Warm Porcelain and Dark Deep Forest Slate.</em></p>
</div>

- **`artifact_canvas` (`HolmArtifactCanvasView`)**: 2D visual artifact verification canvas (`single`, `compare` Before/After, `gallery`), outcome check pills (`pass`/`fail`/`warn`/`pending`), security-hardened local image loading, and click-to-pin spatial feedback (`target_type: "point"` with normalized `x`/`y` coordinates).
- **`node_graph` (`HolmNodeGraphView`)**: Universal declarative topology (`dag`, `state`, `layers`; `lr` / `tb`) with deterministic Kahn layering, status badges, interactive node selection, and inline node notes (`target_type: "node"`).
- **`interval_track` (`HolmIntervalTrackView`)**: Hierarchical execution waterfall (`waterfall`, `swimlane`, `gantt`) with collapsible parent spans, metric badges, inline span inspector, and span flagging (`target_type: "span"`).
- **`choice_cards` & Unified Feedback Envelope**: Structured tradeoff comparison cards (`single`/`multi`) with **`allow_custom: true` by default** (built-in `"Other / My own idea"` card, `target_id: "__custom__"`) inside a resizable **`880×760`** floating panel returning unified `selections` + `annotations` JSON straight back to your agent.

---

## Developer Primitives

<div align="center">
<p>
  <img src="./site/assets/loop-dev-primitives.webp" alt="Holm v1.2.0 Developer Primitives showcase: native SwiftUI CodeDiff (Unified and Split), collapsible LogStream with level filters, and searchable JsonTree in Light Warm Porcelain and Dark Deep Forest Slate." width="880" />
</p>
<p><em>3 new IR v1.1 Developer Primitives (<code>38 → 41</code>) rendered natively in Light Warm Porcelain and Dark Deep Forest Slate — zero WebViews, zero inline scripts.</em></p>
</div>

- **`code_diff` (`HolmCodeDiffView`)**: Unified and side-by-side Split diff views, dual line numbers, `+N` / `-M` badges, single-pass syntax highlighting across 13 languages, bounded LCS diffing, Copy Diff, and direct embedding inside `request_human_decision` floating panels (`sections[].kind = "code_diff"`).
- **`log_stream` (`HolmLogStreamView`)**: Structured CI, test, and benchmark logs with collapsible `::group::` sections, interactive `All` / `Info` / `Warn` / `Error` filter pills, expandable detail rows, and live 300ms SQLite WAL hot-reload.
- **`json_tree` (`HolmJsonTreeView`)**: Collapsible JSON inspector with configurable expand depth, live key/value search, Expand/Collapse All, Copy JSON, right-click Copy Path / Copy Value, and XSS-safe `<details>` offline HTML export.
- **Nordic Deep Pine Green + Hover-Clean Craft**: Unified Warm Porcelain (`#F6F7F2`) / Deep Forest Slate (`#111513`) and Pine Green (`#15584D` / `#4FB89C`) palette across SwiftUI and offline HTML, hover-revealed trailing row actions (zero stacked blue squares), opaque-backed Ghost Sandbox Preview, and compact monotonic `v2`/`v1` Time Machine.

---

## Agent → Native UI → Human → Agent

<div align="center">
<p>
  <img src="./site/assets/hero-15s-a2ui-ghost-timemachine-en.webp" alt="Holm v1.2.0 15-second loop: one-sentence prompt to opaque-backed real-data SwiftUI Ghost Sandbox Preview, one-click Apply, and compact v2/v1 Cmd+Shift+T Time Machine lossless rollback." width="880" />
</p>
<p><em>1-sentence change → opaque-backed SwiftUI Ghost Sandbox Preview → 1-click Apply → compact <code>v2</code>/<code>v1</code> <code>⌘⇧T</code> Time Machine lossless rollback.</em></p>
</div>

Holm v1.4.0 turns your local Mac app into a zero-network native UI surface for external AI coding agents:

- **Bidirectional Native macOS Decision Panels (`request_human_decision`, `--allow-ui`)**: Coding agents request structured human approvals, typed parameter forms, inline `artifact_canvas` / `node_graph` / `interval_track` / `choice_cards` / `code_diff` / `log_stream` / `json_tree` sections (all 8 section kinds inside a resizable `880×760` floating SwiftUI panel) backed by a SQLite v9 local-only mailbox (`mcp_panel_requests`, zero `oplog` / sync pollution), returning a unified `selections` + `annotations` JSON envelope. Pure-`std` stdin monitoring handles `notifications/cancelled`, EOF cleanup, race-safe timeouts, FIFO queuing, and redacted local audit logs.
- **Deterministic Pure-Rust A2UI Adapter (`render_a2ui_island`, A2UI v0.8 / v0.9 / v1.0)**: Translates declarative A2UI surfaces inside `holm-ir` onto the 44-primitive `IslandSpec IR v1.2` contract (100% backward-compatible with IR v1.0 & v1.1) with cycle, depth, and size DoS guards. Supports both ephemeral decision panels and Gate 1–4 validated persistent islands (`dry_run` by default; `mode: "create"` requires `--allow-shape` and locks new islands to `(1,0,0)` read-only permissions with validated initial rows).
- **MCP Apps `ui://` Resources (`resources/list`, `resources/read`)**: Serves zero-network single-file offline island HTML (`ui://holm/islands/<id>`, MIME `text/html;profile=mcp-app`) in fail-closed synthetic-data mode by default (`FullArchive` requires explicit `--allow-archive-export`), guarded by a 1 MiB resource cap and progressive `_meta.ui` annotations.
- **Strict 15-Tool Whitelist & Official MCP Registry (`server.json`)**: `holm mcp` exposes **15 tools** (6 read-only/dry-run always on + 5 `--allow-write` + 3 `--allow-shape` incl. `render_a2ui_island` + 1 `--allow-ui` `request_human_decision`) plus `resources/list` and `resources/read`. Schema-validated [`server.json`](./server.json) (`io.github.tony-sha/holm`, `2025-12-11/server.schema.json`) ships at repo root.

---

## 4 Coding-Agent Workspaces

| Workspace | MCP / A2UI Flow | What You Get Locally on macOS |
| --- | --- | --- |
| **Structured Approval Flows** | `request_human_decision` (`--allow-ui`) | Floating native SwiftUI confirmation & parameter forms for risky migrations, release gates, or PR decisions — returning typed JSON straight back to Claude Code / Codex. |
| **Experiment & Benchmark Dashboards** | `render_a2ui_island` + `VisualPlot` | Live comfort bands, reference lines, and side-by-side `CompareSlider` diffs rendered against local SQLite rows, validated through Gates 1–4 with Ghost preview & `⌘⇧T` Time Machine rollback. |
| **Agent-Fed Task Inbox** | `add_record` / `batch_add_records` / `quick_capture` (`--allow-write`) | Per-island permission-locked inbox with drag-to-reorder lists (`sortable`), 3-column Kanban boards, debounced search, and instant Menu Bar quick view. |
| **Local Knowledge Cards** | `ui://holm/islands/<id>` + `export_html` | Portable, zero-network single-file HTML cards (CSP `sha256-`, synthetic-data safe by default) and optional zero-knowledge E2EE sync across your Apple devices. |

---

## Why True Native

| Capability | Holm (`Rust Core + Native SwiftUI`) | Electron / WebView | React Native / Flutter | Closed No-Code |
| --- | --- | --- | --- | --- |
| **Agent-to-Human Native UI** | Native macOS floating MCP decision panels (`request_human_decision` across 8 section kinds incl. `ArtifactCanvas`/`NodeGraph`/`IntervalTrack`/`ChoiceCards`/`CodeDiff`/`LogStream`/`JsonTree`), deterministic A2UI → 44 SwiftUI primitives, `⌘K` / `⌘J` / `⌘⇧N` / `⌘⇧T`, Apple Keychain | Browser DOM inside a heavy shell or ad-hoc webview | JS bridge or custom canvas; no desktop-native MCP panel shell | Vendor cloud web player |
| **Safe Runtime Malleability** | 4-gate deterministic validator (`:memory:` SQLite Backup dry-run), self-healing retries, real-data Ghost Sandbox Preview & lossless Time Machine rollback | Unconstrained HTML/JS mutation risks corrupting state | Structural shifts require bundle/AOT rebuilds | Locked to vendor schemas |
| **Offline Local-First Privacy** | SQLite v9 WAL on-device (**16 local-only tables** isolated from sync), fail-closed `ui://` synthetic previews, explicit BYOK or local Ollama | Often relies on cloud backends or bundled Chromium | Requires custom local DB & privacy boundary | Data & logic hosted in vendor cloud |
| **Zero-Network Rust Core** | **100% of core logic** across **12 synchronous Rust crates** (`holm-ir`, `holm-expr`, `holm-storage`, `holm-sync`, `holm-runtime`, `holm-validator`, `holm-agent-bridge`, `holm-model-hub`, `holm-html`, `holm-cli`, `holm-ffi`, `holm-eval`) | Shares web bundle, duplicates OS glue | Duplicates native data & sync bridges | Closed proprietary runtime |

---

## Built-in Starter Workspaces

On first launch, Holm installs **4 offline Coding-Agent starter workspaces** in [`./seeds/`](./seeds/) — ready to use with zero API key, localized bidirectionally (EN ↔ ZH), and exportable as single-file offline HTML:

| Workspace | Archetype & Style | Source | What It Demonstrates |
| --- | --- | --- | --- |
| **Agent Approvals** | `hero_cockpit` · Native · Pine | [`seeds/agent_approvals.json`](./seeds/agent_approvals.json) | Structured MCP decision ledger, live `CodeDiff` patch preview, searchable `JsonTree` audit viewer, client filter chips, and hover-clean row actions. |
| **Eval Cockpit** | `hero_cockpit` · Native · Pine | [`seeds/eval_cockpit.json`](./seeds/eval_cockpit.json) | Live `VisualPlot` P95 comfort band with 120ms/80ms SLA lines, collapsible `LogStream` benchmark trace, `CompareSlider` diffs, and `log_eval_run` form. |
| **Agent Task Inbox** | `workbench_split` · Bento Glass · Pine | [`seeds/agent_task_inbox.json`](./seeds/agent_task_inbox.json) | `NaturalDraftCard` quick queue, dynamic 3-lane Kanban (`queued` / `in_progress` / `verified`), and 6-dot `SortableList`. |
| **Local Knowledge Cards** | `editorial_magazine` · Editorial Paper · Slate | [`seeds/local_knowledge_cards.json`](./seeds/local_knowledge_cards.json) | Live `SearchBar` filtering across ADRs & runbooks, MicroAtoms timeline cards, collapsible `add_card` form, and `ui://` offline HTML. |

Looking for personal life & daily tracker islands (`Decision Journal`, `Life Lab`, `Weekend Handoff`, `Temporary Rule Lab`, `Object Afterlife`, `User Manual of Me`, `Caffeine Tracker`, `Daily Ledger`, `Habit Pulse`)? All 9 remain intact in [`./seeds/`](./seeds/) and all **18 curated personal & classic templates** (36 offline HTML previews) are live in the [Holm Template Gallery](https://tony-sha.github.io/holm/gallery/).

### Real-Time Shaping Loop

Every structural change—whether from an external agent via `render_a2ui_island` / `patch_island` or interactively inside Holm (`⌘J` Point-to-Edit / `⌘⇧N` New Island)—passes the same deterministic pipeline:

1. **True Point-to-Edit & IoC Step Loop**: Full-tree hit testing with breadcrumb ascent selects any card or nested node (`⌘J`). Swift `async/await` (`URLSession`) drives Rust's synchronous `begin_shape` / `step_shape` / `refine_shape` state machine (`NeedLlm` / `ReadyForPreview`).
2. **Deterministic Repair, 4-Gate Validation & Self-Healing**: Safe normalization runs before 4 deterministic gates. **Gate 3** runs a page-level `rusqlite::backup::Backup` shadow dry-run in `:memory:` and redacts raw values in diagnostics (up to 6 total attempts: 1 initial + 5 self-heal retries).
3. **Real-Data Ghost Sandbox Preview**: `GhostPreviewBanner` renders the candidate revision against real local SQLite data with a diff summary before you choose **Apply** or **Discard**.
4. **Time Machine Lossless Rollback (`⌘⇧T`)**: Immutable `revisions` rows validate Gate 2 + Gate 3 against live records before moving `head_rev_id`—never deleting a single row of `records`.

---

## Architecture

```mermaid
flowchart LR
    Agent["External Coding Agents\nClaude Code · Codex · Cursor · Claude Desktop"]
    MCP["Local Stdio MCP + ui:// Apps\nHolm.app/Contents/Helpers/holm\n15 Tools · A2UI v0.8/0.9/1.0 · resources"]
    Core["holm-core (12 Synchronous Rust Crates)\nholm-ir · holm-expr · holm-runtime · holm-validator · holm-sync · holm-html · holm-cli · holm-eval"]
    Shell["Apple-First Native SwiftUI Shell\nmacOS 15+ (Primary) · iOS 18+ (Companion)\nUniFFI Flat Arena · Floating Decision Panel"]
    Store["SQLite v9 WAL (Local-First)\n16 Local-Only Tables (mcp_panel_requests)\nOptional Zero-Knowledge E2EE Sync"]

    Agent <-- "JSON-RPC 2.0 stdio" --> MCP
    MCP <--> Core
    Shell <-- "UniFFI Flat Arena & Actions" --> Core
    Core <--> Store
    Shell <-- "Panel Mailbox Watermark + BYOK URLSession" --> Store
```

<details>
<summary>Repository Structure (12 Rust Crates, Apple Multiplatform Project & MCP Registry)</summary>

```text
holm/
├── LICENSE                           # MIT License (Copyright (c) 2026 tony-sha)
├── server.json                       # Official MCP Registry manifest (io.github.tony-sha/holm, v1.4.0)
├── packages/holm-mcp/                # Zero-dependency npm stdio MCP launcher (`npx -y holm-mcp`)
├── skills/holm-mcp/SKILL.md          # Proactive agent skill (`npx skills add tony-sha/holm`)
├── .claude-plugin/                   # Claude Code native plugin & marketplace manifest
├── rust-toolchain.toml               # Tracks stable Rust toolchain and Apple targets
├── Cargo.toml                        # Rust workspace (12 crates, MIT license)
├── crates/
│   ├── holm-ir/                      # IR v1.2 (44 primitives, backward-compatible with v1.0/v1.1) + deterministic A2UI adapter
│   ├── holm-expr/                    # Two-tier expression sandbox, streak/month fns, RefreshPolicy
│   ├── holm-storage/                 # SQLite v9 WAL (16 local-only tables incl. mcp_panel_requests), oplog, Backup
│   ├── holm-sync/                    # Pure synchronous zero-knowledge E2EE sync (XChaCha20-Poly1305, BIP-39)
│   ├── holm-runtime/                 # 5-stage Query DAG pipeline, flat ResolvedArena & Action executor
│   ├── holm-validator/               # 4 deterministic validation gates + redacted DiagnosticError
│   ├── holm-agent-bridge/            # IR pruning, deterministic repair, synthetic mocks, Step Loop & Eval runner
│   ├── holm-model-hub/               # Explicit model selection, provider presets, codecs and diagnostics
│   ├── holm-html/                    # Pure-Rust zero-network single-file offline HTML codec (MCP Apps ui://)
│   ├── holm-cli/                     # Zero-network `holm` CLI + 15-tool stdio MCP server (bundled in Contents/Helpers/holm)
│   ├── holm-ffi/                     # Mozilla UniFFI flat boundary (HolmEngine) & built-in uniffi-bindgen
│   └── holm-eval/                    # Offline-first Golden Eval v2 harness & multi-model runner (zero tokio)
├── apple/
│   ├── Package.swift                 # Swift 6 Package (HolmCoreBinary, HolmCoreFFI, HolmKit, HolmMacApp, HolmSiteCapture)
│   ├── Holm.xcodeproj/               # Checked-in macOS 15+ / iOS 18+ Xcode project (scripts/gen_xcodeproj.py)
│   ├── HolmKit/                      # Generated UniFFI bindings, 44 SwiftUI primitives, McpDecisionPanel, Shaper, Sync
│   ├── HolmApp/                      # Multiplatform SwiftUI shell (Shared / macOS / iOS / Resources)
│   └── HolmMacAppTests/              # macOS shell & sidebar navigation tests
├── android/                          # Frozen v1.0.0 Jetpack Compose Android preview baseline & UniFFI Kotlin bindings
├── packaging/                        # Homebrew Cask (with `holm` binary stanza), iOS export template & UniFFI MPL-2.0 text
├── fastlane/                         # F-Droid / IzzyOnDroid bilingual metadata (frozen v1.0.0 Android baseline)
├── seeds/                            # 4 Coding-Agent default starter workspaces + 9 personal/classic seeds (IR v1.0)
├── evals/                            # 10 deterministic cases + 20 Golden Eval v2 cases + reports
├── site/                             # Bilingual static launch site (EN `/` + ZH `/zh/`, 18-template offline gallery)
├── scripts/                          # bootstrap, build-xcframework, package-macos-app/dmg, build/check-site, audit-launch
├── docs/                             # IR v1.0 formal spec, architecture designs & installation/Gatekeeper docs
├── .github/                          # Issue templates & CI workflows
├── CONTRIBUTING.md                   # Local setup, conventions, and PR checklist
└── SECURITY.md                       # Privacy boundaries, Keychain isolation & vulnerability reporting
```

</details>

---

## Privacy

Holm treats local privacy as an architectural invariant, not a policy toggle. See [`SECURITY.md`](./SECURITY.md) for full details:

- **Zero Telemetry**: No analytics SDKs, crash trackers, or background beacons; `holm-ffi` and `holm-cli` have zero network crates in their dependency trees.
- **SQLite v9 Isolation (16 Local-Only Tables)**: `mcp_panel_requests`, `mcp_audit_log`, `mcp_island_permissions`, agent sessions/routines, and media refs never write to `oplog` or leave your device via sync.
- **Fail-Closed MCP Permissions & `ui://` Resources**: `holm mcp` defaults to read-only (0 DB writes). Record writes require `--allow-write` + per-island `can_write_data=1`; shaping requires `--allow-shape`; native panels require `--allow-ui`; `ui://holm/islands/<id>` serves synthetic demo data unless `--allow-archive-export` is explicitly passed.
- **Record Rows Stay Local in BYOK Shaping**: External BYOK requests send your instruction/history, pruned local IR slices, `SchemaSpec`, and up to **3 locally synthesized mock records** (`MAX_SYNTHETIC_SAMPLES = 3`). Gate 3 redacts raw values in diagnostics. Local Ollama (`http://localhost:11434/v1`) avoids remote calls completely.
- **Signing-Dependent Credential Storage**: `PlatformSecretStore` uses Apple Keychain in stable Team-signed builds. Ad-hoc signed macOS builds store keys in `~/Library/Application Support/Holm/secrets.json` (`0600` file in `0700` dir), never in SQLite or `UserDefaults`.
- **Optional Zero-Knowledge E2EE Sync**: Data lives in SQLite WAL (`~/Library/Application Support/Holm/holm.sqlite`). Opt-in `holm-sync` encrypts increments with XChaCha20-Poly1305 + BIP-39 recovery key over user-chosen folder (`iCloud Drive` / local), WebDAV, or S3-compatible storage—no Holm cloud backend exists.

---

## Roadmap

- **Phase 0 & Phase 1 — Rust Core, Apple SwiftUI Foundation, E2EE Sync & Golden Eval v2** *(Implemented)*
- **v0.2.0 – v0.4.0 — Offline HTML Codec, Android Compose Baseline, 12 Themes, 9 Creative Primitives & System Entry** *(Released)*
- **v0.5.0 — Built-in Local Agent Loop, Smart Form Fill, Obsidian Sync & Initial Local MCP** *(Released)*
- **v0.6.0 — IR v1.0 Visual System (38 Primitives), Living Primitives, Ask-to-Pin & Today Space** *(Released)*
- **v1.0.0 — Frozen `IslandSpec IR v1.0` Contract, 9 Built-in Islands, 18-Template Gallery & Cross-Platform Accessibility** *(Released)*
  - Frozen 38-primitive IR v1.0 specification (`docs/ir-v1.0-spec.md`), 9 bilingual starter islands, 5 in-island capture primitives, BYOK cloud voice transcription, 18-template / 36-preview offline HTML gallery, and the frozen Jetpack Compose Android preview baseline (`Holm-1.0.0-android-preview.apk`).
- **v1.1.0 — Native A2UI / MCP Shell, Bidirectional Decision Panels, MCP Apps `ui://` & Bundled CLI** *(Released)*
  - **Bidirectional macOS native MCP decision panels (`request_human_decision`, `--allow-ui`)** backed by SQLite v9 local-only `mcp_panel_requests` mailbox (16 local-only tables) and content-change watermark filtering.
  - **Pure-Rust A2UI (v0.8 / v0.9 / v1.0) adapter (`render_a2ui_island`)** lowering declarative agent UI onto the frozen 38-primitive IR v1.0 with Gate 1–4 validation and DoS guards.
  - **15-tool local MCP server + MCP Apps `ui://` resources (`resources/list`, `resources/read`)** in fail-closed synthetic-data mode by default, plus Official MCP Registry [`server.json`](./server.json) (`io.github.tony-sha/holm`).
  - **Bundled CLI & Homebrew Cask**: `Holm.app/Contents/Helpers/holm` ships inside `Holm-1.1.0-macos-arm64.dmg` and exposes `holm` via Homebrew Cask; Android remains on the frozen `v1.0.0` preview baseline.
- **v1.1.1 — Default Coding-Agent Starter Workspaces, `holm-mcp` npm Launcher, `SKILL.md` & Homebrew Tap** *(Released)*
  - First-launch Apple installs open directly into **4 Coding-Agent starter workspaces** (`Agent Approvals`, `Eval Cockpit`, `Agent Task Inbox`, `Local Knowledge Cards`) with full EN ↔ ZH overlays, while keeping all 9 personal/classic seeds intact on disk and in the 18-template gallery.
  - Added zero-dependency **`packages/holm-mcp`** (`npx -y holm-mcp`) with Official MCP Registry `packages[]` integration and hardened OIDC publish workflows, proactive **`skills/holm-mcp/SKILL.md`** + `.claude-plugin/`, unified `brew install --cask tony-sha/tap/holm`, and bidirectional hero loops in EN & ZH.
- **v1.2.0 — 3 Developer Primitives (`38 → 41`), Nordic Pine Brand Craft, Hover Actions & Ghost/Time Machine Fixes** *(Released)*
  - Added **`code_diff`**, **`log_stream`**, and **`json_tree`** end-to-end across Rust (`IR v1.1`), Gates 1–4, UniFFI, offline XSS-safe HTML, A2UI lowering, floating `request_human_decision` panels, SwiftUI `HolmKit`, and the 4 starter workspaces.
  - Unified macOS/iOS and offline HTML styling to **Nordic Deep Pine Green + Warm Porcelain**, replaced stacked blue row squares with hover-revealed actions + `.contextMenu`, fixed `GhostPreviewBanner` text bleed and compact monotonic `v2`/`v1` `TimeMachineView`, and refreshed `og-card.png` and promo media.
- **v1.2.1 — Coding-Agent Default Copy Alignment & Split Diff Line Number Fix** *(Released)*
  - Aligned default placeholder and starter prompt copy across Apple workspace surfaces with Coding-Agent workflows, fixed Split diff right-pane context line numbers, and added the TensorBlock MCP Index badge.
- **v1.3.0 — 3 Universal Command & Verification Primitives (`41 → 44`), `choice_cards` & Unified MCP Feedback Envelope** *(Released)*
  - Added **`artifact_canvas`** (click-to-pin Before/After visual QA), **`node_graph`** (Kahn-layered DAG/state/layers topology), and **`interval_track`** (hierarchical waterfall/swimlane/gantt) end-to-end across Rust (`IR v1.2`), Gates 1–4, UniFFI, offline HTML, A2UI lowering, and SwiftUI `HolmKit`.
  - Added MCP **`choice_cards`** (default `allow_custom: true` inline `"Other / My own idea"` card) and unified **`selections` + `annotations`** bidirectional feedback envelope inside a resizable **`880×760`** floating panel, plus `loop-command-primitives.webp`, refreshed `og-card.png`, and expanded `skills/holm-mcp/SKILL.md`.
- **v1.3.1 — Non-Activating Floating MCP Decision Panel Fix** *(Released)*
  - Added `.nonactivatingPanel` and `becomesKeyOnlyIfNeeded = true` on `McpDecisionPanelController` with `orderFrontRegardless()` so incoming `request_human_decision` panels float visibly without stealing keyboard focus from your terminal or editor.
- **v1.4.0 — First-Minute UX & Shell Focus** *(Current)*
  - **Zero-model progressive disclosure & First-Minute Welcome Card**: Hide unconfigured BYOK model/TalkBar/`Shape` clutter on macOS by default (auto-revealed once any model is configured; iOS untouched), and add the dismissible **Agent Shell Ready** Welcome Card with 1-click CLI copy pills and an in-process `"Try a Live Panel"` preview (no SQLite writes).
  - **Recent Decisions desk & window activation**: Added read-only resolved panel history (`list_recent_mcp_panel_requests`) across storage, UniFFI, and macOS sidebar **Recent Decisions**, plus `onOpenIsland` bringing the main window to the front.
  - **Smart defaults & zero-key CLI**: Added `choice_cards` native hex `swatches` (with deterministic `#RRGGBB` auto-extraction), 4 domain `preset` profiles (`compare_options`, `visual_qa`, `blast_radius_gate`, `architecture_brief`), `holm demo`, and read-only-by-default `holm setup claude-code`. Developer ID notarization and Intel Mac builds remain future work.

---

## Contributing & Documentation

Contributions are welcome! Read [`CONTRIBUTING.md`](./CONTRIBUTING.md) before opening a pull request, or explore:

- [CHANGELOG](./CHANGELOG.md) · [Installation & Gatekeeper Guide](./docs/launch/INSTALL.md) · [Official MCP Registry `server.json`](./server.json)
- [IR v1.0 Formal Specification](./docs/ir-v1.0-spec.md) · [Phase 1 Engineering Design Specification (Chinese)](./docs/phase-1-design.md)
- [Security & Privacy Policy](./SECURITY.md)
- [Bug Report](./.github/ISSUE_TEMPLATE/bug_report.yml) & [Feature / Island Template Request](./.github/ISSUE_TEMPLATE/feature_request.yml)
- [Built-in Starter Islands](./seeds/), [Deterministic Evals](./evals/core_deterministic_cases.json) & [Golden Eval v2](./evals/golden_cases_v2.json)
- **License**: [MIT License](./LICENSE) — Copyright (c) 2026 tony-sha
