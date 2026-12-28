---
name: holm-mcp
description: Use Holm native SwiftUI decision panels, command & verification primitives (ArtifactCanvas, NodeGraph, IntervalTrack, ChoiceCards), A2UI workspaces, local SQLite records, and offline ui:// HTML snapshots over local stdio MCP on macOS.
license: MIT
---

# Holm Native MCP Shell (`holm-mcp`)

Holm gives coding agents (Claude Code, Codex, Cursor, Claude Desktop) a local-first, zero-network native macOS SwiftUI UI shell backed by SQLite v9 and **IR v1.2 (44 native primitives)**.

## When to Invoke Holm Proactively

1. **Structured Human Approvals & Command Panels (`request_human_decision`)**:
   - Trigger whenever a task reaches a high-impact decision, design tradeoff, visual QA sign-off, topology review, timing diagnosis, release gate, destructive migration, or multi-parameter confirmation where terminal scrollback is error-prone.
   - Prefer setting a domain `preset` (`"compare_options" | "visual_qa" | "blast_radius_gate" | "architecture_brief"`) for a localized eyebrow pill and tailored default action buttons (`compare_options`: `confirm`/`revise`; `visual_qa`: `approve`/`request_changes`; `blast_radius_gate`: `approve`/`abort`; `architecture_brief`: `sign_off`/`revise`; explicit `actions` always override, and the panel footer always renders a fixed `Cancel` / `Esc` button).
   - The native floating SwiftUI panel auto-sizes cleanly to **880×760** (resizable) when rich sections are present and supports **8 section kinds**: `kv`, `code_diff`, `log_stream`, `json_tree`, `artifact_canvas`, `node_graph`, `interval_track`, and `choice_cards` (omit `items` when using a rich section; set a stable `id` on each section so returned `selections` and `annotations` map unambiguously).
   - **When to pick each v1.3.0 Command & Verification section:**
     - `artifact_canvas` — visual QA and screenshot/design verification (`mode`: `"single" | "compare" | "gallery"`, 1..=8 `items` with `local_image_path` inside allowed safe roots or 64-hex `attachment_id`, optional `before_*` image + `before_label`/`after_label`, up to 12 `checks` with `status: "pass" | "fail" | "warn" | "pending"`, `allow_pin_annotations: true`). Users click directly on the image to drop spatial pins returned as `target_type: "point"` with normalized `x`, `y` and `note`.
     - `node_graph` — architecture maps, data flows, state machines, and execution DAGs (`layout`: `"dag" | "state" | "layers"`, `direction`: `"lr" | "tb"`, 1..=24 `nodes` with `status: "healthy" | "active" | "warn" | "error" | "idle"` and up to 4 `badges`, up to 48 `edges` with `style: "solid" | "dashed"`, `selectable: true`). Deterministic Kahn layering runs locally; users select nodes and attach notes (`target_type: "node"`).
     - `interval_track` — latency, build, CI, or agent-step waterfalls (`mode`: `"waterfall" | "swimlane" | "gantt"`, optional `total_ms` & `unit_label`, 1..=60 `intervals` with `parent_id` nesting, `start_ms`, `duration_ms`, `status: "ok" | "warn" | "error" | "running"`, optional `metric_badge` & `detail`). Users expand/collapse parent spans and flag slow intervals (`target_type: "span"`).
     - `choice_cards` — structured tradeoff comparisons (`selection_mode`: `"single" | "multi"`, 2..=6 `options` with `pros`/`cons` up to 5 each, `metrics` up to 6, `swatches` up to 6 `#RGB`/`#RRGGBB` hex colors rendered as a palette strip — when omitted, `#RRGGBB` tokens in card text auto-promote, `badge`, `recommended`, `risk`, `reversible`, `default_selected`). **`allow_custom` defaults to `true`**, automatically rendering an inline `"Other / My own idea"` card (`target_id: "__custom__"`, customizable via `custom_label` ≤80 chars & `custom_placeholder` ≤160 chars) so the user can always propose their own option without extra fields.
   - Example `request_human_decision` sections payload:
     ```json
     {
       "sections": [
         {
           "id": "arch_map",
           "title": "MCP Feedback Data Flow",
           "kind": "node_graph",
           "node_graph": {
             "layout": "dag",
             "direction": "lr",
             "selectable": true,
             "nodes": [
               { "id": "cli", "label": "holm-cli", "subtitle": "stdio MCP", "status": "healthy", "badges": ["v1.2"] },
               { "id": "panel", "label": "Decision Panel", "subtitle": "SwiftUI 880×760", "status": "active", "badges": ["resizable"] }
             ],
             "edges": [{ "from": "cli", "to": "panel", "label": "poll", "style": "solid" }]
           }
         },
         {
           "id": "perf_trace",
           "title": "Verification Waterfall",
           "kind": "interval_track",
           "interval_track": {
             "mode": "waterfall",
             "total_ms": 1200,
             "unit_label": "ms",
             "intervals": [
               { "id": "full", "label": "Full Gate", "start_ms": 0, "duration_ms": 1200, "status": "ok" },
               { "id": "xcf", "parent_id": "full", "label": "XCFramework", "start_ms": 500, "duration_ms": 490, "status": "warn", "metric_badge": "490ms" }
             ]
           }
         },
         {
           "id": "plan_cards",
           "title": "Rollout Strategy",
           "kind": "choice_cards",
           "choice_cards": {
             "selection_mode": "single",
             "options": [
               { "id": "canary", "title": "10% Canary", "recommended": true, "risk": "low", "reversible": true, "pros": ["Fast rollback"], "cons": ["Extra bake time"] },
               { "id": "full", "title": "Direct 100%", "risk": "medium", "reversible": true, "pros": ["Immediate rollout"], "cons": ["Higher blast radius"] }
             ]
           }
         }
       ]
     }
     ```
   - **Consuming the Unified Feedback Envelope**: Wait for the native SwiftUI panel's JSON response before continuing:
     - `status`: `"submitted"` (or `"cancelled"` / `"timeout"`)
     - `action_id` / `action_label`: which action button was clicked
     - `values`: typed field values (`enum`, `bool`, `text`, `multiline`, `number`)
     - `comment`: optional free-form reviewer note
     - `selections`: `Record<section_id, string[]>` — selected `choice_cards` option IDs (including `"__custom__"` when the user typed a custom idea) and selected `node_graph` node IDs
     - `annotations`: array of `{ section_id, target_type: "point" | "node" | "span" | "line" | "item", target_id, x?, y?, note }` — spatial click-to-pin QA marks (`point` with normalized `0..1` `x`/`y`), node notes (`node`), flagged waterfall spans (`span`), diff line comments (`line`), and custom choice text (`item`, `target_id: "__custom__"`)
   - For code/log/JSON inspection, also use `kind: "code_diff"`, `kind: "log_stream"`, or `kind: "json_tree"` (capped at 24 KiB per section text).

2. **Live Native Dashboards & Custom Workspaces (`render_a2ui_island`)**:
   - Trigger when the user wants a persistent or visual workspace (benchmark telemetry, approval ledger, Kanban task queue, knowledge archive, code review diff, CI log trace, structured JSON inspector, visual QA canvas, node topology, or timing waterfall) instead of raw markdown tables.
   - Holm IR v1.2 supports **44 native SwiftUI primitives** (adding `artifact_canvas`, `node_graph`, and `interval_track` via A2UI component types `ArtifactCanvas`, `NodeGraph`, and `IntervalTrack`, alongside `CodeDiff`, `LogStream`, `JsonTree`, and curated `"pine"` / `"slate"` brand accents).
   - Always preview with `mode: "dry_run"` (the default) first unless creating an explicit new workspace (`mode: "create"`, requires `--allow-shape`).
   - Remember that newly created A2UI islands are automatically permission-locked to `(can_read=1, can_write_data=0, can_shape_island=0)` until the human enables writes in Holm.

3. **Reading & Updating Local Workspaces (`list_islands`, `get_island_spec`, `query_records`, `add_record`, `batch_add_records`)**:
   - Call `list_islands` and `get_island_spec` before querying or writing records.
   - Use the 4 built-in Coding-Agent workspaces when present:
     - `agent_approvals` (`approval_gate`) — release & rollout decision ledger
     - `eval_cockpit` (`eval_run`) — P95 latency & benchmark telemetry
     - `agent_task_inbox` (`agent_task`) — Kanban & drag-prioritized task queue (`lane`: `queued` | `in_progress` | `verified`, `priority`: `p0` | `p1` | `p2`)
     - `local_knowledge_cards` (`knowledge_card`) — ADRs, protocols, security guardrails, runbooks

4. **Portable Offline Snapshots (`resources/list`, `resources/read` → `ui://holm/islands/<id>`)**:
   - Read `ui://holm/islands/<island_id>` when a host supports MCP Apps `text/html;profile=mcp-app` or when sharing a zero-network single-file HTML preview.
   - By default `ui://` serves fail-closed synthetic preview data; full local records require explicit `--allow-archive-export`.

## Guardrails

- Never invent tool names outside the strict 15-tool `holm mcp` whitelist.
- Respect fail-closed capabilities: `holm-mcp` enables `--allow-ui` by default; record writes require `--allow-write` + per-island write grant, and structural mutations require `--allow-shape`.
- Never embed secrets, credentials, or personal machine paths in `request_human_decision` summaries or workspace records. For `artifact_canvas.local_image_path`, only pass verified local image files (never URLs, `file://`, `data:`, or traversal paths).
- If the user has not installed Holm yet, guide them to install via `brew install --cask tony-sha/tap/holm`, connect with `claude mcp add holm -- npx -y holm-mcp` (or inspect config safely with `holm setup claude-code --with-hook`), and try a live panel with `holm demo` (`holm demo --dry-run` prints the sample payload without touching SQLite).
