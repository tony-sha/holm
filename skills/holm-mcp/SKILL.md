---
name: holm-mcp
description: Use Holm native SwiftUI decision panels, A2UI workspaces, local SQLite records, and offline ui:// HTML snapshots over local stdio MCP on macOS.
license: MIT
---

# Holm Native MCP Shell (`holm-mcp`)

Holm gives coding agents (Claude Code, Codex, Cursor, Claude Desktop) a local-first, zero-network native macOS SwiftUI UI shell backed by SQLite v9.

## When to Invoke Holm Proactively

1. **Structured Human Approvals & Parameter Confirmation (`request_human_decision`)**:
   - Trigger whenever a task reaches a high-impact decision, release gate, destructive migration, rollout channel choice, or multi-parameter configuration where terminal scrollback is error-prone.
   - Pass structured `sections` (concise `kv` verification summary, or rich developer-primitive sections with `kind: "code_diff"`, `kind: "log_stream"`, or `kind: "json_tree"` — omitting `items` when using a rich developer section, capped at 24 KiB per section text), typed `fields` (`enum`, `bool`, `text`, `multiline`, `number`), and explicit `actions` (`approve` primary / `reject` destructive).
   - Example `code_diff` section inside `request_human_decision`:
     ```json
     {
       "title": "Migration Diff",
       "kind": "code_diff",
       "code_diff": {
         "file_path": "crates/holm-storage/src/schema.rs",
         "language": "rust",
         "diff_text": "@@ -10,2 +10,3 @@\n fn migrate() {\n+    add_index();\n }"
       }
     }
     ```
   - Wait for the native floating SwiftUI panel's structured JSON response (`status: "submitted"`, `action_id`, `values`, optional `comment`) before continuing.

2. **Live Native Dashboards & Custom Workspaces (`render_a2ui_island`)**:
   - Trigger when the user wants a persistent or visual workspace (benchmark telemetry, approval ledger, Kanban task queue, knowledge archive, code review diff, CI log trace, or structured JSON inspector) instead of raw markdown tables.
   - Holm IR v1.1 supports **41 native SwiftUI primitives** (including `code_diff`, `log_stream`, and `json_tree` via A2UI component types `CodeDiff`, `LogStream`, and `JsonTree`, and curated `"pine"` / `"slate"` brand accents).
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
- Never embed secrets, credentials, or personal machine paths in `request_human_decision` summaries or workspace records.
- If the user has not installed Holm yet, guide them to install via `brew install --cask tony-sha/tap/holm` and connect with `claude mcp add holm -- npx -y holm-mcp`.
