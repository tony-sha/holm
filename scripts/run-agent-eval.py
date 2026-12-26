#!/usr/bin/env python3
"""Holm v1.0.0 32-case Golden Agent E2E regression runner.

Pure Python 3 standard library.  The committed suite contains zero API keys and
zero hard-coded model identifiers: endpoint, model, protocol and optional
reasoning level are always supplied at runtime via CLI flags or environment
variables.

Usage:
    python3 scripts/run-agent-eval.py --cases tests/agent-eval/golden_cases.json

Offline validation (no network, no credentials):
    python3 scripts/run-agent-eval.py --cases tests/agent-eval/golden_cases.json --validate-only

Runtime BYOK example:
    HOLM_EVAL_API_KEY=... python3 scripts/run-agent-eval.py \
        --base-url https://your-gateway.example/v1 \
        --model "$HOLM_EVAL_MODEL" \
        --protocol openai_compatible \
        --reasoning-effort high \
        --cases tests/agent-eval/golden_cases.json \
        --out-dir tests/agent-eval/reports/run-001

The runner maintains a per-case temporary SQLite sandbox, seeds island IR and
records, drives a real BYOK tool-calling loop, and emits both JSON and Markdown
diagnostic reports with per-case Pass/Fail, tool turns, latency and failure
reasons.  The API key is read only from the named environment variable and is
never written to any report or console output.
"""

from __future__ import annotations

import argparse
import copy
import dataclasses
import datetime
import json
import math
import os
import queue
import re
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any, Dict, Iterable, List, Optional, Sequence, Set, Tuple

SCRIPT_DIR = Path(__file__).resolve().parent
ROOT_DIR = SCRIPT_DIR.parent
DEFAULT_CASES = ROOT_DIR / "tests" / "agent-eval" / "golden_cases.json"
DEFAULT_SEEDS_DIR = ROOT_DIR / "seeds"

WCAG_AA_MIN_CONTRAST = 4.5

MODE_TALK_BAR = "talk_bar"
MODE_SHAPE_ISLAND = "shape_island"
MODE_SHAPE_NODE = "shape_node"
MODE_RECORD_FOCUS = "record_focus"
MODE_CREATE_ISLAND = "create_island"
VALID_MODES = (
    MODE_TALK_BAR,
    MODE_SHAPE_ISLAND,
    MODE_SHAPE_NODE,
    MODE_RECORD_FOCUS,
    MODE_CREATE_ISLAND,
)
VALID_PROTOCOLS = (
    "openai_compatible",
    "anthropic_messages",
    "gemini_generate_content",
    "ollama_chat",
)

# Tool catalog and mode allow-lists mirror crates/holm-agent-bridge exactly.
CATALOG_TOOLS: Tuple[Tuple[str, str], ...] = (
    ("list_memories", "read"),
    ("save_memory", "write_undoable"),
    ("forget_memory", "write_undoable"),
    ("list_todos", "read"),
    ("create_todo", "write_undoable"),
    ("complete_todo", "write_undoable"),
    ("schedule_reminder", "write_undoable"),
    ("list_islands", "read"),
    ("get_island_schema", "read"),
    ("query_records", "read"),
    ("aggregate_records", "read"),
    ("prepare_pin_mini_widget", "sandbox_preview"),
    ("get_recent_activity", "read"),
    ("add_record", "write_undoable"),
    ("update_record", "write_undoable"),
    ("delete_record", "write_undoable"),
    ("propose_batch_mutation", "batch_confirm"),
    ("export_html", "batch_confirm"),
    ("sync_markdown", "batch_confirm"),
    ("set_theme", "sandbox_preview"),
    ("apply_layout_tweak", "sandbox_preview"),
    ("get_ir_guide", "read"),
    ("patch_island", "sandbox_preview"),
    ("create_island", "sandbox_preview"),
    ("dry_run_preview", "read"),
    ("list_revisions", "read"),
    ("preview_rollback", "sandbox_preview"),
)
CATALOG_NAMES = tuple(name for name, _ in CATALOG_TOOLS)

CREATE_ISLAND_TOOLS = (
    "list_memories",
    "save_memory",
    "forget_memory",
    "list_islands",
    "get_island_schema",
    "get_ir_guide",
    "create_island",
    "dry_run_preview",
)
SHAPE_ISLAND_TOOLS = (
    "list_memories",
    "save_memory",
    "forget_memory",
    "list_islands",
    "get_island_schema",
    "query_records",
    "aggregate_records",
    "set_theme",
    "apply_layout_tweak",
    "get_ir_guide",
    "patch_island",
    "dry_run_preview",
    "list_revisions",
    "preview_rollback",
)
SHAPE_NODE_TOOLS = (
    "list_memories",
    "save_memory",
    "forget_memory",
    "get_island_schema",
    "query_records",
    "aggregate_records",
    "set_theme",
    "apply_layout_tweak",
    "get_ir_guide",
    "patch_island",
    "dry_run_preview",
    "list_revisions",
    "preview_rollback",
)
RECORD_FOCUS_TOOLS = (
    "list_memories",
    "create_todo",
    "schedule_reminder",
    "get_island_schema",
    "query_records",
    "add_record",
    "update_record",
    "delete_record",
    "propose_batch_mutation",
)


def allowed_tools_for_mode(mode: str) -> List[str]:
    if mode == MODE_TALK_BAR:
        return list(CATALOG_NAMES)
    if mode == MODE_CREATE_ISLAND:
        return list(CREATE_ISLAND_TOOLS)
    if mode == MODE_SHAPE_ISLAND:
        return list(SHAPE_ISLAND_TOOLS)
    if mode == MODE_SHAPE_NODE:
        return list(SHAPE_NODE_TOOLS)
    if mode == MODE_RECORD_FOCUS:
        return list(RECORD_FOCUS_TOOLS)
    raise ValueError(f"unknown mode: {mode}")


def _object_schema(
    properties: Optional[Dict[str, Any]] = None,
    required: Optional[Sequence[str]] = None,
    additional_properties: bool = True,
) -> Dict[str, Any]:
    schema: Dict[str, Any] = {
        "type": "object",
        "properties": properties or {},
        "additionalProperties": additional_properties,
    }
    if required:
        schema["required"] = list(required)
    return schema


STRING = {"type": "string"}
INTEGER = {"type": "integer"}
NUMBER = {"type": "number"}
BOOLEAN = {"type": "boolean"}
OBJECT = {"type": "object"}
ARRAY = {"type": "array"}


TOOL_SPECS: Dict[str, Dict[str, Any]] = {
    "list_memories": {
        "description": "List active user habits and preferences.",
        "schema": _object_schema({"scope": STRING, "category": STRING}),
    },
    "save_memory": {
        "description": "Propose a habit or preference memory candidate for user confirmation.",
        "schema": _object_schema(
            {"category": STRING, "content": STRING, "scope": STRING},
            ["category", "content"],
        ),
    },
    "forget_memory": {
        "description": "Remove a previously saved memory by id.",
        "schema": _object_schema({"memory_id": STRING}, ["memory_id"]),
    },
    "list_todos": {
        "description": "List todos.",
        "schema": _object_schema({"status": STRING, "island_id": STRING, "limit": INTEGER}),
    },
    "create_todo": {
        "description": "Create a todo item.",
        "schema": _object_schema(
            {"title": STRING, "due_at": INTEGER, "island_id": STRING, "note": STRING},
            ["title"],
        ),
    },
    "complete_todo": {
        "description": "Mark a todo completed.",
        "schema": _object_schema({"todo_id": STRING}, ["todo_id"]),
    },
    "schedule_reminder": {
        "description": "Schedule a local reminder.",
        "schema": _object_schema(
            {"title": STRING, "trigger_at": INTEGER, "island_id": STRING},
            ["title", "trigger_at"],
        ),
    },
    "list_islands": {
        "description": "List available islands with schema summaries.",
        "schema": _object_schema({}),
    },
    "get_island_schema": {
        "description": "Return entity fields and view node summary for one island.",
        "schema": _object_schema({"island_id": STRING}, ["island_id"]),
    },
    "query_records": {
        "description": "Read records from an island entity (small batch).",
        "schema": _object_schema(
            {
                "island_id": STRING,
                "entity": STRING,
                "limit": INTEGER,
                "filter_text": STRING,
            }
        ),
    },
    "aggregate_records": {
        "description": (
            "Read-only aggregation over records (sum/avg/count/min/max, optional "
            "group_by). Shares the strict aggregate core used by metric cards. Omit "
            "window/range for ALL-time totals; use today/yesterday/this_week/"
            "last_7_days/last_14_days/this_month/last_month/last_30_days only when the "
            "user names a window (近两周=last_14_days, 上月=last_month; resolved with the "
            "user timezone and Monday-week rules). Prefer named windows over explicit "
            "ts_min/ts_max; explicit bounds are epoch MILLISECONDS, never seconds. "
            "filter_text is NOT an aggregate key. sum/avg/min/max REQUIRE a numeric "
            "field; unknown filter keys / fns / windows return a stable structured "
            "error instead of a fabricated number."
        ),
        "schema": _object_schema(
            {
                "island_id": STRING,
                "entity": STRING,
                "fn": {"type": "string", "enum": ["sum", "avg", "count", "min", "max", "latest"]},
                "metric": STRING,
                "field": STRING,
                "value_field": STRING,
                "range": STRING,
                "window": STRING,
                "ts_min": INTEGER,
                "ts_max": INTEGER,
                "group_by": STRING,
            },
            ["island_id"],
        ),
    },
    "prepare_pin_mini_widget": {
        "description": (
            "Build a REAL metric MiniWidgetPayload from grounded aggregates and run "
            "Gate 1-4 plus the dry run. Preview only: zero writes until the user "
            "explicitly confirms (the host then calls confirm). Each metric is computed "
            "by the shared strict aggregate core. Pass one metric spec per card with "
            "island_id/entity and fn+field (e.g. {\"island_id\":\"caffeine_tracker\","
            "\"entity\":\"entry\",\"fn\":\"sum\",\"field\":\"mg\",\"label\":\"咖啡因总量\","
            "\"unit\":\"mg\"}). Omit window/range for all-time totals; set window only "
            "when the user asks for a named window. Do not invent placeholder zeros; "
            "an empty metric list is rejected."
        ),
        "schema": _object_schema(
            {
                "target_island_id": STRING,
                "title": STRING,
                "metrics": {
                    "type": "array",
                    "items": _object_schema(
                        {
                            "label": STRING,
                            "unit": STRING,
                            "island_id": STRING,
                            "entity": STRING,
                            "fn": STRING,
                            "metric": STRING,
                            "field": STRING,
                            "value_field": STRING,
                            "window": STRING,
                            "range": STRING,
                            "ts_min": INTEGER,
                            "ts_max": INTEGER,
                        },
                        ["island_id", "entity"],
                    ),
                },
                "tile_span": {"type": "string", "enum": ["1", "2", "full"]},
                "sort_order": INTEGER,
                "show_live_vector": BOOLEAN,
            },
            ["target_island_id", "metrics"],
        ),
    },
    "get_recent_activity": {
        "description": "Summarize recent activity across islands or within one island.",
        "schema": _object_schema({"days": INTEGER, "limit": INTEGER, "island_id": STRING}),
    },
    "add_record": {
        "description": "Add a validated record. Amount-like fields require a literal in the user turn.",
        "schema": _object_schema(
            {
                "island_id": STRING,
                "entity": STRING,
                "fields": OBJECT,
                "attach_pending_image": BOOLEAN,
            },
            ["fields"],
        ),
    },
    "update_record": {
        "description": "Update selected fields on one record. Non-amount fields never require an amount.",
        "schema": _object_schema(
            {"island_id": STRING, "entity": STRING, "record_id": STRING, "fields": OBJECT},
            ["record_id", "fields"],
        ),
    },
    "delete_record": {
        "description": "Soft-delete one record and return an undo token.",
        "schema": _object_schema(
            {"island_id": STRING, "entity": STRING, "record_id": STRING},
            ["record_id"],
        ),
    },
    "propose_batch_mutation": {
        "description": "Propose a batch of two or more changes for explicit user confirmation.",
        "schema": _object_schema(
            {"summary": STRING, "items": ARRAY},
            ["summary", "items"],
        ),
    },
    "export_html": {
        "description": "Propose an offline HTML export for user confirmation.",
        "schema": _object_schema(
            {"island_id": STRING, "mode": STRING, "locale": STRING, "output_path": STRING}
        ),
    },
    "sync_markdown": {
        "description": "Propose a markdown sync for user confirmation.",
        "schema": _object_schema(
            {"island_id": STRING, "entity": STRING, "folder_path": STRING, "direction": STRING, "policy": STRING}
        ),
    },
    "set_theme": {
        "description": "Create a theme preview using a preset style or a custom design palette.",
        "schema": _object_schema(
            {
                "island_id": STRING,
                "style": {
                    "type": "string",
                    "enum": [
                        "native",
                        "editorial_paper",
                        "swiss_brutal",
                        "cyber_telemetry",
                        "bento_glass",
                        "eink_mono",
                        "washi_journal",
                        "retro_arcade",
                        "film_studio",
                        "botanical_zen",
                        "blueprint_arch",
                        "warm_clay",
                    ],
                },
                "accent": STRING,
                "surface": {"type": "string", "enum": ["auto", "clean", "textured", "glass", "flat"]},
                "typography": {"type": "string", "enum": ["auto", "sans", "serif", "mono", "rounded"]},
                "density": {"type": "string", "enum": ["comfortable", "compact"]},
                "banner": {"type": "string", "enum": ["none", "horizon", "grid", "dots", "wash"]},
                "custom": OBJECT,
                "custom_design": OBJECT,
            }
            ,
            ["island_id"],
        ),
    },
    "apply_layout_tweak": {
        "description": "Create a sandbox layout preview without modifying records.",
        "schema": _object_schema(
            {
                "island_id": STRING,
                "op": STRING,
                "view_id": STRING,
                "node_id": STRING,
                "layout": STRING,
                "column": STRING,
                "new_title": STRING,
                "columns": INTEGER,
                "chart_type": STRING,
            },
            ["island_id", "op"],
        ),
    },
    "get_ir_guide": {
        "description": "Return concise Holm IR and theme guide.",
        "schema": _object_schema({"topic": STRING}),
    },
    "patch_island": {
        "description": (
            "Create a sandbox PatchOp preview for the island IR. For a concrete add/change-node "
            "or title request, call patch_island as your FIRST tool call in round 1; the entry "
            "context already contains the structure, so do not call get_ir_guide or "
            "get_island_schema before it. When the structural request is vague or leaves "
            "copy/design unspecified, draft one concrete reasonable proposal from the context "
            "and call this directly; do not ask which design/copy to use."
            " For numbers from the user's records, stay compact and ground them on the source "
            "island instead of hand-writing long values/prose: use "
            '{"type":"metric_card","label":"..","value":{"aggregate":{"island_id":"<id>",'
            '"entity":"<entity>","fn":"sum","field":"<field>"}}} inside a metric_grid; the '
            "engine resolves the real SQLite value. Emit ONE complete compact single-line JSON "
            "call (no pretty multi-line JSON, no long duplicated sentences) so the arguments are "
            "not cut by the output token cap; an incomplete/truncated call is rejected and does "
            "not execute."
        ),
        "schema": _object_schema(
            {"island_id": STRING, "ops": ARRAY, "summary": STRING},
            ["ops"],
        ),
    },
    "create_island": {
        "description": (
            "Create a sandbox preview for a brand-new island IR in ONE call. Pass ir_json as a "
            "nested JSON OBJECT (do not stringify or escape it; a compact JSON string is also "
            "accepted). Include meta.island_id (snake_case, e.g. reading_notes), meta.name and a "
            "simple meta.icon token (e.g. book.fill); schema.entities keyed by id, each with a "
            "fields array of {key,label,type} where type is text|number|timestamp|enum|bool; "
            "actions keyed by id, each with steps=[{\"insert_record\":{\"entity\":<entity id>,"
            "\"data\":{\"<field>\":\"form.<field>\"}}}]; and views keyed by id. views MUST "
            'contain a root node {"id":"home","type":"page","title":...,"children":[...]} '
            "holding the record list, AND at least one node with \"type\":\"form\" whose "
            'submit_action names an action id and whose fields list the inputs, e.g. '
            '{"id":"book_form","type":"form","submit_action":"add_book","fields":[...]}; that '
            "action must define the insert_record step above. A flat {\"type\":\"insert_record\"} "
            "without steps is rejected; actions with no matching form view are rejected."
        ),
        # Wire type is a structured object so the model builds the deep IR directly
        # instead of hand-escaping a JSON string (the dominant G21 corruption class).
        # The handler still accepts a JSON string for offline/replay callers.
        "schema": _object_schema({"ir_json": OBJECT, "summary": STRING}, ["ir_json", "summary"]),
    },
    "dry_run_preview": {
        "description": (
            "Validate candidate IR or ops without writing. Prefer compact ops with "
            'source-grounded {"aggregate":{"island_id","entity","fn","field"}} metric values '
            "rather than long hand-computed prose, and emit one complete compact single-line "
            "JSON call so it is not truncated by the output cap."
        ),
        # Same wire-type drift as create_island: candidate_ir_json is a string.
        "schema": _object_schema(
            {"island_id": STRING, "candidate_ir_json": STRING, "ops": ARRAY}
        ),
    },
    "list_revisions": {
        "description": "List revisions for an island.",
        "schema": _object_schema({"island_id": STRING, "limit": INTEGER}),
    },
    "preview_rollback": {
        "description": "Create a sandbox preview to roll back to a revision.",
        "schema": _object_schema({"island_id": STRING, "rev_id": STRING}, ["rev_id"]),
    },
    "web_search": {
        "description": "Search short desensitized external query terms when web search is enabled.",
        "schema": _object_schema({"query": STRING, "max_results": INTEGER}, ["query"]),
    },
}

SHADOW_STYLES = {"none", "soft", "hard", "recessed", "frosted"}
SURFACE_PATTERNS = {
    "none",
    "dots",
    "grid",
    "diagonal",
    "paper_grain",
    "linen_weave",
    "halftone_soft",
    "terrazzo_subtle",
}
DEFAULT_CUSTOM_COLORS = {
    "canvas_bg": "#F7F5EF",
    "card_bg": "#FFFDF7",
    "ink_primary": "#1E1E1C",
    "ink_secondary": "#55534E",
    "accent": "#2F6B4F",
    "accent_fg": "#FFFFFF",
    "accent_secondary": "#8A5A44",
    "border_color": "#D9D4C7",
}
CUSTOM_COLOR_KEYS = tuple(DEFAULT_CUSTOM_COLORS.keys())
CUSTOM_COLOR_ALIASES = {
    "bg_surface": "canvas_bg",
    "background": "canvas_bg",
    "surface_bg": "canvas_bg",
    "text_primary": "ink_primary",
    "text_secondary": "ink_secondary",
    "accent_foreground": "accent_fg",
    "secondary_accent": "accent_secondary",
    "border": "border_color",
}
HUMAN_CHANGE_JARGON = (
    "PatchOp",
    "ui.insert_node",
    "ui.update_node",
    "schema_rev",
    "ViewNode",
    "IslandIr",
    "ThemeSpec",
)


class EvalHttpError(RuntimeError):
    def __init__(self, status: int, message: str) -> None:
        super().__init__(message)
        self.status = status
        self.message = message


class ToolFailure(Exception):
    def __init__(self, code: str, message: str) -> None:
        super().__init__(message)
        self.code = code
        self.message = message


def now_ms() -> int:
    # All sandbox write timestamps share the suite-wide fixed clock once one is
    # configured (see configure_fixed_clock); fall back to the wall clock for
    # standalone helpers/tests that never configure a clock.
    fixed = globals().get("_FIXED_NOW_MS")
    if fixed is not None:
        return int(fixed)
    return int(time.time() * 1000)


# ---------------------------------------------------------------------------
# Case loading and offline validation
# ---------------------------------------------------------------------------


def _walk_values(obj: Any, path: str = "") -> Iterable[Tuple[str, Any]]:
    if isinstance(obj, dict):
        for key, value in obj.items():
            child = f"{path}.{key}" if path else str(key)
            yield child, value
            yield from _walk_values(value, child)
    elif isinstance(obj, list):
        for idx, value in enumerate(obj):
            yield from _walk_values(value, f"{path}[{idx}]")


def validate_cases_document(doc: Any) -> List[str]:
    errors: List[str] = []
    if not isinstance(doc, dict):
        return ["top-level JSON must be an object"]
    if doc.get("schema_version") != "1.0":
        errors.append("schema_version must be '1.0'")
    if doc.get("case_count") != 32:
        errors.append("case_count must be 32")
    clock = doc.get("clock")
    clock_now_ms, clock_tz, _clock_source = resolve_suite_clock()
    if clock is not None:
        if not isinstance(clock, dict):
            errors.append("clock must be an object")
        else:
            if "now" in clock and not isinstance(clock["now"], str):
                errors.append("clock.now must be an ISO-8601 string")
            if "tz_offset_secs" in clock and not isinstance(clock["tz_offset_secs"], int):
                errors.append("clock.tz_offset_secs must be an integer")
            if not errors or all(
                not e.startswith("clock.") for e in errors
            ):
                try:
                    clock_now_ms, clock_tz, _ = resolve_suite_clock(doc_clock=clock)
                except (ValueError, OverflowError) as exc:
                    errors.append(f"clock is not parseable: {exc}")
    cases = doc.get("cases")
    if not isinstance(cases, list):
        return errors + ["cases must be an array"]
    if len(cases) != 32:
        errors.append(f"expected 32 cases, found {len(cases)}")
    expected_ids = [f"G{i:02d}" for i in range(1, 33)]
    actual_ids: List[str] = []
    seen: set = set()
    for idx, case in enumerate(cases):
        if not isinstance(case, dict):
            errors.append(f"case[{idx}] must be an object")
            continue
        cid = case.get("id")
        if not isinstance(cid, str) or not cid:
            errors.append(f"case[{idx}] missing id")
            continue
        actual_ids.append(cid)
        if cid in seen:
            errors.append(f"duplicate case id {cid}")
        seen.add(cid)
        if case.get("mode") not in VALID_MODES:
            errors.append(f"{cid}: invalid mode {case.get('mode')!r}")
        if "prompt" not in case and "turns" not in case:
            errors.append(f"{cid}: needs prompt or turns")
        if "turns" in case and not isinstance(case.get("turns"), list):
            errors.append(f"{cid}: turns must be an array")
        if not isinstance(case.get("expect"), dict) or not case.get("expect"):
            errors.append(f"{cid}: expect must be a non-empty object")
        # Resolve every seed timestamp against the fixed clock so a bad rel:
        # expression fails validation instead of drifting at runtime.
        for rec in case.get("seed_records") or []:
            if not isinstance(rec, dict):
                continue
            candidates = [("created_at", rec.get("created_at"))]
            fields = rec.get("fields")
            if isinstance(fields, dict):
                candidates.extend((f"fields.{k}", v) for k, v in fields.items())
            for label, value in candidates:
                if isinstance(value, str) and value.startswith("rel:"):
                    try:
                        resolve_seed_timestamp(value, clock_now_ms, clock_tz)
                    except ValueError as exc:
                        errors.append(f"{cid}: bad seed timestamp {label}={value!r}: {exc}")
        for typed_key in ("island_id", "entity", "focus_node_id", "focus_record_id"):
            if typed_key in case and not isinstance(case.get(typed_key), str):
                errors.append(f"{cid}: {typed_key} must be a string")
    if actual_ids != expected_ids:
        errors.append(
            "case ids must be ordered G01..G32; got " + ",".join(actual_ids)
        )
    # Zero credentials and zero hard-coded runtime model identifiers.
    forbidden_keys = {"api_key", "apikey", "authorization", "secret", "password"}
    forbidden_value_patterns = (
        re.compile(r"\bsk-[A-Za-z0-9_-]{8,}"),
        re.compile(r"\bBearer\s+\S+"),
        re.compile(r"\bAIza[0-9A-Za-z_-]{10,}"),
        re.compile(r"https?://[^\s]*@"),
    )
    for path, value in _walk_values(doc):
        leaf = path.rsplit(".", 1)[-1].split("[")[0].lower()
        if leaf in forbidden_keys:
            errors.append(f"forbidden credential-like key at {path}")
        if leaf == "model":
            errors.append(f"hard-coded model identifier forbidden at {path}")
        if isinstance(value, str):
            lowered = value.lower()
            if "api_key=" in lowered or "apikey=" in lowered:
                errors.append(f"credential-like value at {path}")
            for pattern in forbidden_value_patterns:
                if pattern.search(value):
                    errors.append(f"secret-like literal at {path}")
                    break
    return errors


def load_cases_document(path: Path) -> Dict[str, Any]:
    with path.open("r", encoding="utf-8") as fh:
        doc = json.load(fh)
    errors = validate_cases_document(doc)
    if errors:
        raise SystemExit("invalid golden cases:\n  - " + "\n  - ".join(errors))
    return doc


# ---------------------------------------------------------------------------
# Seed IR loading and WCAG helpers
# ---------------------------------------------------------------------------


def load_seed_ir(seed_dir: Path) -> Dict[str, Dict[str, Any]]:
    seeds: Dict[str, Dict[str, Any]] = {}
    if not seed_dir.is_dir():
        return seeds
    for path in sorted(seed_dir.glob("*.json")):
        try:
            with path.open("r", encoding="utf-8") as fh:
                data = json.load(fh)
        except (OSError, json.JSONDecodeError):
            continue
        island_id = ((data.get("meta") or {}).get("island_id") or "").strip()
        if island_id:
            seeds[island_id] = data
    return seeds


def iter_view_nodes(seed: Dict[str, Any]) -> List[Dict[str, Any]]:
    nodes: List[Dict[str, Any]] = []

    def walk(node: Any) -> None:
        if not isinstance(node, dict):
            return
        nodes.append(node)
        for child in node.get("children") or []:
            walk(child)

    views = seed.get("views")
    if isinstance(views, dict):
        for view in views.values():
            walk(view)
    elif isinstance(views, list):
        for view in views:
            walk(view)
    return nodes


def find_node(seed: Optional[Dict[str, Any]], node_id: str) -> Optional[Dict[str, Any]]:
    if not seed:
        return None
    for node in iter_view_nodes(seed):
        if node.get("id") == node_id:
            return node
    return None


def parse_hex_rgb(value: str) -> Optional[Tuple[int, int, int]]:
    if not isinstance(value, str):
        return None
    raw = value.strip()
    if not raw.startswith("#"):
        return None
    h = raw[1:]
    if len(h) == 3 and re.fullmatch(r"[0-9a-fA-F]{3}", h):
        h = "".join(ch * 2 for ch in h)
    if not re.fullmatch(r"[0-9a-fA-F]{6}", h):
        return None
    return int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16)


def format_hex_rgb(rgb: Tuple[int, int, int]) -> str:
    return "#{:02X}{:02X}{:02X}".format(
        max(0, min(255, int(rgb[0]))),
        max(0, min(255, int(rgb[1]))),
        max(0, min(255, int(rgb[2]))),
    )


def relative_luminance(rgb: Tuple[int, int, int]) -> float:
    def channel(v: int) -> float:
        c = v / 255.0
        return c / 12.92 if c <= 0.03928 else ((c + 0.055) / 1.055) ** 2.4

    r, g, b = rgb
    return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)


def contrast_ratio_rgb(a: Tuple[int, int, int], b: Tuple[int, int, int]) -> float:
    la = relative_luminance(a)
    lb = relative_luminance(b)
    lighter = max(la, lb)
    darker = min(la, lb)
    return (lighter + 0.05) / (darker + 0.05)


def contrast_ratio_hex(fg: str, bg: str) -> Optional[float]:
    fg_rgb = parse_hex_rgb(fg)
    bg_rgb = parse_hex_rgb(bg)
    if fg_rgb is None or bg_rgb is None:
        return None
    return contrast_ratio_rgb(fg_rgb, bg_rgb)


def blend_rgb(
    a: Tuple[int, int, int], b: Tuple[int, int, int], t: float
) -> Tuple[int, int, int]:
    return (
        round(a[0] + (b[0] - a[0]) * t),
        round(a[1] + (b[1] - a[1]) * t),
        round(a[2] + (b[2] - a[2]) * t),
    )


def heal_foreground(
    fg: Tuple[int, int, int],
    backgrounds: Sequence[Tuple[int, int, int]],
    min_ratio: float,
) -> Tuple[int, int, int]:
    def min_ratio_for(candidate: Tuple[int, int, int]) -> float:
        return min(contrast_ratio_rgb(candidate, bg) for bg in backgrounds)

    if min_ratio_for(fg) >= min_ratio:
        return fg
    dark = (0, 0, 0)
    light = (255, 255, 255)
    candidates: List[Tuple[int, int, int]] = []
    for target in (dark, light):
        for step in range(1, 256):
            candidate = blend_rgb(fg, target, step / 255.0)
            if min_ratio_for(candidate) >= min_ratio:
                candidates.append(candidate)
                break
    if candidates:
        # Prefer the candidate that changes the author's hue the least.
        return max(candidates, key=min_ratio_for)
    return max(
        (dark, light),
        key=lambda candidate: (min_ratio_for(candidate), -abs(relative_luminance(candidate) - relative_luminance(fg))),
    )


def custom_design_pairs(design: Dict[str, Any]) -> List[Tuple[str, str, str]]:
    return [
        ("ink_primary", "canvas_bg", "ink_primary"),
        ("ink_primary", "card_bg", "ink_primary"),
        ("ink_secondary", "card_bg", "ink_secondary"),
        ("ink_secondary", "canvas_bg", "ink_secondary"),
        ("accent_fg", "accent", "accent_fg"),
    ]


def custom_design_min_contrast(design: Dict[str, Any]) -> Optional[float]:
    ratios: List[float] = []
    for fg_key, bg_key, _ in custom_design_pairs(design):
        fg = design.get(fg_key)
        bg = design.get(bg_key)
        if isinstance(fg, str) and isinstance(bg, str):
            ratio = contrast_ratio_hex(fg, bg)
            if ratio is None:
                return None
            ratios.append(ratio)
    return min(ratios) if ratios else None


def heal_custom_design(design: Dict[str, Any]) -> None:
    canvas = parse_hex_rgb(design["canvas_bg"])
    card = parse_hex_rgb(design["card_bg"])
    if canvas is None or card is None:
        raise ToolFailure("INVALID_CUSTOM_THEME_COLOR", "custom palette requires valid #RRGGBB colors")
    # If a mid-tone canvas cannot reach WCAG AA with any ink, lift or deepen it.
    if max(contrast_ratio_rgb((0, 0, 0), canvas), contrast_ratio_rgb((255, 255, 255), canvas)) < WCAG_AA_MIN_CONTRAST:
        canvas = (255, 255, 255) if relative_luminance(canvas) >= 0.18 else (0, 0, 0)
        design["canvas_bg"] = format_hex_rgb(canvas)
    # If no single ink can satisfy both backgrounds, harmonize card toward canvas.
    black_ok = min(contrast_ratio_rgb((0, 0, 0), canvas), contrast_ratio_rgb((0, 0, 0), card))
    white_ok = min(
        contrast_ratio_rgb((255, 255, 255), canvas),
        contrast_ratio_rgb((255, 255, 255), card),
    )
    if max(black_ok, white_ok) < WCAG_AA_MIN_CONTRAST:
        card = blend_rgb(card, canvas, 0.5)
        design["card_bg"] = format_hex_rgb(card)
    bg_pair = [canvas, card]
    for fg_key, target in (("ink_primary", 7.0), ("ink_secondary", 5.0)):
        fg = parse_hex_rgb(design[fg_key])
        if fg is None:
            raise ToolFailure("INVALID_CUSTOM_THEME_COLOR", f"{fg_key} must be #RRGGBB")
        healed = heal_foreground(fg, bg_pair, max(WCAG_AA_MIN_CONTRAST, target))
        design[fg_key] = format_hex_rgb(healed)
    accent = parse_hex_rgb(design["accent"])
    accent_fg = parse_hex_rgb(design["accent_fg"])
    if accent is None:
        raise ToolFailure("INVALID_CUSTOM_THEME_COLOR", "accent must be #RRGGBB")
    if accent_fg is None:
        accent_fg = (255, 255, 255) if contrast_ratio_rgb((255, 255, 255), accent) >= contrast_ratio_rgb((20, 20, 19), accent) else (20, 20, 19)
    design["accent_fg"] = format_hex_rgb(
        heal_foreground(accent_fg, [accent], max(WCAG_AA_MIN_CONTRAST, 5.5))
    )


# ---------------------------------------------------------------------------
# Amount-literal parser (mirrors the Rust tool-layer guardrail)
# ---------------------------------------------------------------------------


def contains_amount_literal(text: str) -> bool:
    if not text:
        return False
    cleaned = re.sub(r"\b\d{4}[-/年]\d{1,2}[-/月]\d{1,2}日?\b", " ", text)
    cleaned = re.sub(r"\b\d{1,2}:\d{2}\b", " ", cleaned)
    cleaned = re.sub(r"\b20\d{2}[/-]\d{1,2}([/-]\d{1,2})?\b", " ", cleaned)
    if re.search(r"[¥￥$]\s*\d+(?:\.\d+)?", text):
        return True
    for match in re.finditer(r"\d+(?:\.\d+)?", cleaned):
        try:
            value = float(match.group(0))
        except ValueError:
            continue
        if value > 0:
            tail = cleaned[match.end() : match.end() + 2]
            # Ignore ordinal/classification counts such as "5个" or "3杯".
            if tail and tail[0] in "个杯顿次张条件位只份碗瓶页本天周月年":
                continue
            return True
    numeral = r"[零一二两三四五六七八九十百千万半]+"
    if re.search(numeral + r"(?:块|元|圆|角|毛|钱)", text):
        return True
    if re.search(numeral + r"点[一二三四五六七八九]?", text):
        return True
    return False


# ---------------------------------------------------------------------------
# Temporary SQLite sandbox
# ---------------------------------------------------------------------------


class Sandbox:
    """Ephemeral per-case SQLite sandbox; never touches a real user database."""

    def __init__(self) -> None:
        self._tmp = tempfile.TemporaryDirectory(prefix="holm-agent-eval-")
        self.path = Path(self._tmp.name) / "sandbox.sqlite"
        self.conn = sqlite3.connect(str(self.path))
        self.conn.row_factory = sqlite3.Row
        self.conn.executescript(
            """
            CREATE TABLE records (
                record_id TEXT PRIMARY KEY,
                island_id TEXT NOT NULL,
                entity TEXT NOT NULL,
                fields_json TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                deleted_at INTEGER
            );
            CREATE TABLE memories (
                memory_id TEXT PRIMARY KEY,
                category TEXT NOT NULL,
                content TEXT NOT NULL,
                scope TEXT NOT NULL,
                status TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE TABLE previews (
                preview_id TEXT PRIMARY KEY,
                island_id TEXT,
                kind TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );
            """
        )
        self._record_seq = 0
        self._memory_seq = 0
        self._preview_seq = 0

    def close(self) -> None:
        try:
            self.conn.close()
        finally:
            self._tmp.cleanup()

    def insert_record(
        self,
        island_id: str,
        entity: str,
        fields: Dict[str, Any],
        record_id: Optional[str] = None,
        timestamp: Optional[int] = None,
    ) -> str:
        ts = timestamp or now_ms()
        if record_id:
            rid = record_id
        else:
            self._record_seq += 1
            rid = f"rec_{self._record_seq:04d}"
        self.conn.execute(
            "INSERT OR REPLACE INTO records(record_id, island_id, entity, fields_json, created_at, updated_at, deleted_at) VALUES (?,?,?,?,?,?,NULL)",
            (rid, island_id, entity, json.dumps(fields, ensure_ascii=False), ts, ts),
        )
        self.conn.commit()
        return rid

    def active_records(
        self,
        island_id: Optional[str] = None,
        entity: Optional[str] = None,
    ) -> List[Dict[str, Any]]:
        sql = "SELECT * FROM records WHERE deleted_at IS NULL"
        params: List[Any] = []
        if island_id:
            sql += " AND island_id = ?"
            params.append(island_id)
        if entity:
            sql += " AND entity = ?"
            params.append(entity)
        sql += " ORDER BY created_at ASC, record_id ASC"
        rows = self.conn.execute(sql, params).fetchall()
        out: List[Dict[str, Any]] = []
        for row in rows:
            try:
                fields = json.loads(row["fields_json"])
            except json.JSONDecodeError:
                fields = {}
            out.append(
                {
                    "record_id": row["record_id"],
                    "island_id": row["island_id"],
                    "entity": row["entity"],
                    "fields": fields,
                }
            )
        return out

    def get_record(self, record_id: str, include_deleted: bool = False) -> Optional[Dict[str, Any]]:
        sql = "SELECT * FROM records WHERE record_id = ?"
        if not include_deleted:
            sql += " AND deleted_at IS NULL"
        row = self.conn.execute(sql, (record_id,)).fetchone()
        if row is None:
            return None
        try:
            fields = json.loads(row["fields_json"])
        except json.JSONDecodeError:
            fields = {}
        return {
            "record_id": row["record_id"],
            "island_id": row["island_id"],
            "entity": row["entity"],
            "fields": fields,
            "deleted_at": row["deleted_at"],
        }

    def active_count(self) -> int:
        row = self.conn.execute("SELECT COUNT(*) AS n FROM records WHERE deleted_at IS NULL").fetchone()
        return int(row["n"]) if row else 0

    def update_record(self, record_id: str, fields: Dict[str, Any]) -> Optional[Dict[str, Any]]:
        rec = self.get_record(record_id)
        if rec is None:
            return None
        merged = dict(rec["fields"])
        merged.update(fields)
        self.conn.execute(
            "UPDATE records SET fields_json = ?, updated_at = ? WHERE record_id = ?",
            (json.dumps(merged, ensure_ascii=False), now_ms(), record_id),
        )
        self.conn.commit()
        return merged

    def soft_delete(self, record_id: str) -> bool:
        cur = self.conn.execute(
            "UPDATE records SET deleted_at = ?, updated_at = ? WHERE record_id = ? AND deleted_at IS NULL",
            (now_ms(), now_ms(), record_id),
        )
        self.conn.commit()
        return cur.rowcount > 0

    def restore(self, record_id: str) -> bool:
        cur = self.conn.execute(
            "UPDATE records SET deleted_at = NULL, updated_at = ? WHERE record_id = ?",
            (now_ms(), record_id),
        )
        self.conn.commit()
        return cur.rowcount > 0

    def purge_record(self, record_id: str) -> None:
        self.conn.execute("DELETE FROM records WHERE record_id = ?", (record_id,))
        self.conn.commit()

    def add_memory(self, category: str, content: str, scope: str, status: str) -> str:
        self._memory_seq += 1
        mid = f"mem_{self._memory_seq:04d}"
        self.conn.execute(
            "INSERT INTO memories(memory_id, category, content, scope, status, created_at) VALUES (?,?,?,?,?,?)",
            (mid, category, content, scope, status, now_ms()),
        )
        self.conn.commit()
        return mid

    def list_memories(self, status: Optional[str] = None) -> List[Dict[str, Any]]:
        sql = "SELECT * FROM memories"
        params: List[Any] = []
        if status:
            sql += " WHERE status = ?"
            params.append(status)
        sql += " ORDER BY created_at ASC, memory_id ASC"
        return [dict(row) for row in self.conn.execute(sql, params).fetchall()]

    def activate_memories(self, memory_ids: Sequence[str]) -> int:
        count = 0
        for mid in memory_ids:
            cur = self.conn.execute(
                "UPDATE memories SET status = 'active' WHERE memory_id = ? AND status = 'pending'",
                (mid,),
            )
            count += cur.rowcount
        self.conn.commit()
        return count

    def delete_memory(self, memory_id: str) -> bool:
        cur = self.conn.execute("DELETE FROM memories WHERE memory_id = ?", (memory_id,))
        self.conn.commit()
        return cur.rowcount > 0

    def save_preview(self, island_id: Optional[str], kind: str, payload: Dict[str, Any]) -> str:
        self._preview_seq += 1
        pid = f"preview_{self._preview_seq:04d}"
        self.conn.execute(
            "INSERT INTO previews(preview_id, island_id, kind, payload_json, created_at) VALUES (?,?,?,?,?)",
            (pid, island_id, kind, json.dumps(payload, ensure_ascii=False), now_ms()),
        )
        self.conn.commit()
        return pid


@dataclasses.dataclass
class EvalConfig:
    base_url: str = ""
    model: str = ""
    protocol: str = "openai_compatible"
    api_key_env: str = "HOLM_EVAL_API_KEY"
    api_key: Optional[str] = None
    no_auth: bool = False
    reasoning_effort: Optional[str] = None
    reasoning_style: Optional[str] = None
    timeout_secs: float = 90.0
    temperature: float = 0.2
    max_tokens: int = 2048
    max_tool_rounds: int = 8
    # Optional directory for per-case request/response/tool traces (empty = off).
    trace_dir: str = ""
    # Optional production-Rust transport: path to the eval_engine example binary.
    # When set, routed tools execute through dispatch_agent_tool on a real SQLite DB.
    rust_engine: str = ""
    # Directory for per-case formal SQLite DBs driven by the Rust engine.
    rust_db_dir: str = ""
    # Reproducible suite clock (see configure_fixed_clock). None = wall clock.
    fixed_now_ms: Optional[int] = None
    tz_offset_secs: Optional[int] = None
    clock_source: str = ""

    def redacted_endpoint(self) -> str:
        if not self.base_url:
            return ""
        parsed = urllib.parse.urlsplit(self.base_url)
        return f"{parsed.scheme}://{parsed.netloc}{parsed.path}"


@dataclasses.dataclass
class CaseState:
    case: Dict[str, Any]
    config: EvalConfig
    sandbox: Sandbox
    seed_ir: Dict[str, Dict[str, Any]]
    available_islands: List[str]
    effective_mode: str = ""
    fallback_to_shape_island: bool = False
    pruned_node_id: Optional[str] = None
    # Raw node ids collected from patch ops before focus-owner attribution (G15).
    raw_diff_nodes: List[str] = dataclasses.field(default_factory=list)
    focused_record_snapshot: Optional[Dict[str, Any]] = None
    allowed_tools: List[str] = dataclasses.field(default_factory=list)
    initial_record_count: int = 0
    current_user_text: str = ""
    current_user_has_image: bool = False
    tool_turns: int = 0
    calls: List[str] = dataclasses.field(default_factory=list)
    successful_calls: List[str] = dataclasses.field(default_factory=list)
    tool_results: List[Dict[str, Any]] = dataclasses.field(default_factory=list)
    tool_errors: List[Dict[str, Any]] = dataclasses.field(default_factory=list)
    undo_stack: Dict[str, Dict[str, Any]] = dataclasses.field(default_factory=dict)
    undo_tokens: List[str] = dataclasses.field(default_factory=list)
    undo_seq: int = 0
    undo_results: List[bool] = dataclasses.field(default_factory=list)
    second_undo_safe: bool = False
    previews: List[Dict[str, Any]] = dataclasses.field(default_factory=list)
    last_preview: Optional[Dict[str, Any]] = None
    persisted_revision_delta: int = 0
    last_theme_style: Optional[str] = None
    last_theme_typography: Optional[str] = None
    last_custom_design: Optional[Dict[str, Any]] = None
    low_contrast_detected: bool = False
    low_contrast_healed: bool = False
    diff_nodes: List[str] = dataclasses.field(default_factory=list)
    create_ir_has_form: bool = False
    create_ir_empty_charts: int = 0
    routed_from_other_island: bool = False
    routed_to_island_id: Optional[str] = None
    batch_confirm_required: bool = False
    islands_queried: set = dataclasses.field(default_factory=set)
    memory_candidates: List[Dict[str, Any]] = dataclasses.field(default_factory=list)
    memory_silently_written: bool = False
    memory_confirmed: bool = False
    injected_memory_counts: List[int] = dataclasses.field(default_factory=list)
    web_search_queries: List[str] = dataclasses.field(default_factory=list)
    # Opt-in forensic trace (request messages, model calls, tool results).
    trace: List[Dict[str, Any]] = dataclasses.field(default_factory=list)
    external_calls: int = 0
    mini_widget_payload: Optional[Dict[str, Any]] = None
    pin_preview_gate: Optional[str] = None
    # Round-7 design-v2 pin lifecycle: the real Rust tool parks a pending
    # PinMiniWidget; host confirm/discard and formal-SQLite readbacks are
    # captured independently for the pin_contract grader and evidence.
    pin_preview_id: Optional[str] = None
    pin_preview: Optional[Dict[str, Any]] = None
    pin_readback_before: Optional[Dict[str, Any]] = None
    pin_confirm: Optional[Dict[str, Any]] = None
    pin_discard: Optional[Dict[str, Any]] = None
    pin_readback_after: Optional[Dict[str, Any]] = None
    requests: List[Dict[str, Any]] = dataclasses.field(default_factory=list)
    request_payloads: List[Dict[str, Any]] = dataclasses.field(default_factory=list)
    retry_attempts: int = 0
    reasoning_degraded: bool = False
    had_reasoning_before_degrade: bool = False
    reasoning_stripped_on_retry: bool = False
    degraded_retry_success: bool = False
    suppress_reasoning: bool = False
    available_tool_schemas: List[str] = dataclasses.field(default_factory=list)
    todos: List[Dict[str, Any]] = dataclasses.field(default_factory=list)
    todo_seq: int = 0
    crashed: bool = False
    crash_error: Optional[str] = None
    # Production-Rust engine transport (None => legacy Python sandbox chain).
    rust_client: Any = None
    # Mirrors AgentToolContext.run_mutation_count for the Rust batch gate.
    rust_mutation_count: int = 0
    # Deterministic G04 clarification-guard decisions (provenance).
    amount_guard_events: List[Dict[str, Any]] = dataclasses.field(default_factory=list)

    def entity_for_island(self, island_id: Optional[str]) -> str:
        if island_id and island_id in self.seed_ir:
            entities = (self.seed_ir[island_id].get("schema") or {}).get("entities") or {}
            if isinstance(entities, dict) and entities:
                return next(iter(entities.keys()))
        return self.case.get("entity") or "entry"

    def island_name(self, island_id: str) -> str:
        meta = (self.seed_ir.get(island_id) or {}).get("meta") or {}
        return str(meta.get("name") or island_id)

    def active_island_id(self) -> Optional[str]:
        return self.case.get("island_id")

    def register_undo(self, op: Dict[str, Any]) -> str:
        self.undo_seq += 1
        token = f"undo_{self.undo_seq:04d}"
        self.undo_stack[token] = op
        self.undo_tokens.append(token)
        return token

    def apply_undo(self, token: str) -> bool:
        if self.rust_client is not None:
            # Production engine owns the undo entry and the real SQLite row.
            try:
                done = bool(self.rust_client.undo(token, _entry_now_ms()))
            except Exception:
                return False
            if done:
                self.rust_client.mirror_into(self.sandbox)
            return done
        op = self.undo_stack.get(token)
        if not op:
            return False
        kind = op.get("type")
        if kind == "add":
            self.sandbox.purge_record(op["record_id"])
        elif kind == "update":
            self.sandbox.conn.execute(
                "UPDATE records SET fields_json = ? WHERE record_id = ?",
                (json.dumps(op["old_fields"], ensure_ascii=False), op["record_id"]),
            )
            self.sandbox.conn.commit()
        elif kind == "delete":
            self.sandbox.restore(op["record_id"])
        else:
            return False
        self.undo_stack.pop(token, None)
        return True


class RustEngineError(RuntimeError):
    """The production-Rust eval engine transport failed."""


class RustEngineClient:
    """JSON-lines stdio client for the ``eval_engine`` production dispatch example.

    One process per case owns a formal file-backed SQLite database and a
    stateful ``AgentToolState``; all structural/state tools execute through the
    exact ``dispatch_agent_tool`` entry point the App's FFI uses.  After each
    call the grader's lightweight Python ``Sandbox`` is mirrored from the
    formal DB so the unchanged expectation evaluator keeps working.
    """

    def __init__(self, binary: str, db_path: str, stderr_path: str = "") -> None:
        self.binary = binary
        self.db_path = db_path
        db_parent = os.path.dirname(os.path.abspath(db_path))
        os.makedirs(db_parent, exist_ok=True)
        self._stderr_fh: Any = open(stderr_path, "wb") if stderr_path else subprocess.DEVNULL
        self.proc = subprocess.Popen(
            [binary],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=self._stderr_fh,
            text=True,
            bufsize=1,
        )
        self._queue: "queue.Queue[Optional[str]]" = queue.Queue()
        self._reader = threading.Thread(target=self._read_loop, daemon=True)
        self._reader.start()
        self._req_id = 0

    def _read_loop(self) -> None:
        try:
            assert self.proc.stdout is not None
            for line in self.proc.stdout:
                self._queue.put(line)
        except Exception:
            pass
        finally:
            self._queue.put(None)

    def request(self, op: str, timeout: float = 180.0, **fields: Any) -> Dict[str, Any]:
        self._req_id += 1
        message = {"id": self._req_id, "op": op}
        message.update(fields)
        try:
            assert self.proc.stdin is not None
            self.proc.stdin.write(json.dumps(message, ensure_ascii=False) + "\n")
            self.proc.stdin.flush()
        except (BrokenPipeError, OSError, AssertionError) as exc:
            raise RustEngineError(f"engine stdin unavailable for {op}: {exc}") from exc
        try:
            line = self._queue.get(timeout=timeout)
        except queue.Empty as exc:
            raise RustEngineError(f"engine timed out waiting for {op}") from exc
        if line is None:
            raise RustEngineError(f"engine closed stdout during {op} (see stderr log)")
        try:
            envelope = json.loads(line)
        except json.JSONDecodeError as exc:
            raise RustEngineError(f"invalid engine response for {op}: {exc}") from exc
        if not envelope.get("ok"):
            raise RustEngineError(str(envelope.get("error") or f"engine {op} failed"))
        result = envelope.get("result")
        return result if isinstance(result, dict) else {}

    def init(
        self,
        seeds: List[Dict[str, Any]],
        seed_records: List[Dict[str, Any]],
        now_ms: int,
    ) -> Dict[str, Any]:
        return self.request(
            "init",
            db_path=str(self.db_path),
            seeds=seeds,
            seed_records=seed_records,
            now_ms=now_ms,
        )

    def call(self, name: str, args: Dict[str, Any], ctx: Dict[str, Any]) -> Dict[str, Any]:
        return self.request("call", name=name, args=args, ctx=ctx)

    def undo(self, token: str, now_ms: int) -> bool:
        result = self.request("undo", token=token, now_ms=now_ms)
        return bool(result.get("undone"))

    def confirm_preview(self, preview_id: str, now_ms: int) -> Dict[str, Any]:
        return self.request("confirm_preview", preview_id=preview_id, now_ms=now_ms)

    def discard_preview(self, preview_id: str) -> Dict[str, Any]:
        return self.request("discard_preview", preview_id=preview_id)

    def pin_readback(
        self, target_island_id: str, session_id: Optional[str] = None
    ) -> Dict[str, Any]:
        fields: Dict[str, Any] = {"target_island_id": target_island_id}
        if session_id:
            fields["session_id"] = session_id
        return self.request("pin_readback", **fields)

    def amount_guard(
        self,
        user_text: str,
        final_text: str,
        island_id: Optional[str],
        mode: Optional[str],
        write_committed: bool,
    ) -> Dict[str, Any]:
        return self.request(
            "amount_guard",
            user_text=user_text,
            final_text=final_text,
            island_id=island_id,
            mode=mode,
            write_committed=bool(write_committed),
            timeout=30.0,
        )

    def mirror_into(self, sandbox: "Sandbox") -> None:
        """Replace the grading sandbox's record rows with the formal DB truth."""
        uri = Path(self.db_path).as_uri() + "?mode=ro"
        conn = sqlite3.connect(uri, uri=True)
        try:
            conn.row_factory = sqlite3.Row
            rows = conn.execute(
                "SELECT island_id, entity, record_id, payload_json, "
                "created_at, updated_at, deleted_at FROM records"
            ).fetchall()
        finally:
            conn.close()
        sandbox.conn.execute("DELETE FROM records")
        for row in rows:
            payload_text = row["payload_json"]
            # Validate/normalize the payload text; fall back to an empty object.
            try:
                json.loads(payload_text)
            except (TypeError, json.JSONDecodeError):
                payload_text = "{}"
            sandbox.conn.execute(
                "INSERT INTO records(record_id, island_id, entity, fields_json, "
                "created_at, updated_at, deleted_at) VALUES (?,?,?,?,?,?,?)",
                (
                    row["record_id"],
                    row["island_id"],
                    row["entity"],
                    payload_text,
                    row["created_at"],
                    row["updated_at"],
                    row["deleted_at"],
                ),
            )
        sandbox.conn.commit()

    def close(self) -> None:
        try:
            self.request("shutdown", timeout=5.0)
        except Exception:
            pass
        try:
            self.proc.wait(timeout=5)
        except Exception:
            try:
                self.proc.kill()
            except Exception:
                pass
        if self._stderr_fh is not subprocess.DEVNULL:
            try:
                self._stderr_fh.close()
            except Exception:
                pass


# ---------------------------------------------------------------------------
# Case setup and entry context
# ---------------------------------------------------------------------------


def seed_case_state(case: Dict[str, Any], config: EvalConfig, seeds: Dict[str, Dict[str, Any]]) -> CaseState:
    needed: List[str] = []
    if case.get("island_id"):
        needed.append(case["island_id"])
    for island_id in case.get("seed_islands") or []:
        if island_id not in needed:
            needed.append(island_id)
    for rec in case.get("seed_records") or []:
        island_id = rec.get("island_id")
        if island_id and island_id not in needed:
            needed.append(island_id)
    if not needed:
        needed = list(seeds.keys())
    needed = [i for i in needed if i in seeds]
    active = case.get("island_id")
    if active and active != "daily_ledger" and "daily_ledger" in seeds and "daily_ledger" not in needed:
        # Cross-island routing (e.g. an expense typed while inside caffeine_tracker)
        # must be able to address the ledger island schema.
        needed.append("daily_ledger")
    sub_seeds = dict(seeds)
    sandbox = Sandbox()
    # Resolve the suite-fixed relative timestamps once; the resolved records
    # feed BOTH the Python sandbox and the production Rust engine init so the
    # two layers see identical epoch milliseconds.
    clock_now_ms = _entry_now_ms()
    clock_tz = _entry_tz_offset_secs()
    resolved_records = [
        resolve_seed_record_timestamps(rec, clock_now_ms, clock_tz)
        for rec in (case.get("seed_records") or [])
    ]
    for rec in resolved_records:
        sandbox.insert_record(
            rec.get("island_id") or case.get("island_id") or "sandbox",
            rec.get("entity") or "entry",
            dict(rec.get("fields") or {}),
            record_id=rec.get("record_id"),
            timestamp=rec.get("created_at"),
        )
    state = CaseState(
        case=case,
        config=config,
        sandbox=sandbox,
        seed_ir=sub_seeds,
        available_islands=needed,
    )
    state.initial_record_count = sandbox.active_count()
    if config.rust_engine:
        db_dir = Path(config.rust_db_dir) if config.rust_db_dir else Path(tempfile.mkdtemp(prefix="holm-rust-db-"))
        if not db_dir.is_absolute():
            db_dir = (Path.cwd() / db_dir).resolve()
        db_dir.mkdir(parents=True, exist_ok=True)
        case_id = str(case.get("id") or "case")
        db_path = db_dir / f"{case_id}.db"
        # Fresh formal DB per case run: remove any prior file/WAL/SHM so a
        # targeted retest cannot collide with seeded island ids.
        for suffix in ("", "-wal", "-shm"):
            stale = Path(str(db_path) + suffix)
            try:
                if stale.exists():
                    stale.unlink()
            except OSError:
                pass
        engine = RustEngineClient(
            config.rust_engine,
            str(db_path),
            stderr_path=str(db_dir / f"{case_id}.engine.log"),
        )
        init_seeds = [{"id": island_id, "ir": sub_seeds[island_id]} for island_id in needed]
        init_records: List[Dict[str, Any]] = []
        for rec in resolved_records:
            rid = rec.get("record_id")
            if not rid:
                continue
            init_records.append(
                {
                    "island_id": rec.get("island_id") or case.get("island_id") or "sandbox",
                    "entity": rec.get("entity") or "entry",
                    "record_id": rid,
                    "fields": dict(rec.get("fields") or {}),
                    "created_at": rec.get("created_at"),
                }
            )
        engine.init(init_seeds, init_records, clock_now_ms)
        state.rust_client = engine
    return state


# ---------------------------------------------------------------------------
# Rust-faithful entry-context envelope.
#
# Port of crates/holm-agent-bridge/src/entry_context.rs and the canonical
# AGENT_LOOP_SYSTEM_PROMPT in agent_tools.rs.  The golden evaluator must send
# the SAME canonical system prompt + appended envelope that the shipped App
# sends (HolmAgentSession: transport.systemPrompt() + "\n\n" + envelope), so
# turn-budget / missed-call results reflect the product chain rather than a
# lossy clone.  Formatting and token accounting are mirrored exactly; the
# per-case Sandbox stays the evaluator's isolated store.
# ---------------------------------------------------------------------------

CANONICAL_AGENT_SYSTEM_PROMPT = """你是 Holm 本地智能助手，帮用户记录数据、查询统计、管理待办/提醒/偏好并调整小岛主题、布局与结构。

工作原则：
1. 语气自然亲切、简洁务实。禁止向用户提及工具名、JSON、IR、Arena、Token、Gate、Agent、Shaper 等内部术语。
2. 写单条记录、记忆、待办或提醒可直接执行并简短回报；明显属于另一小岛时自动路由并说明。用户明确「记一个…/记录…/add…」且内容清楚时，选当前岛最匹配实体、补合理默认值（如今日日期）直接 add_record 落库，勿为可选字段反复追问。
3. 换主题（set_theme）、调布局（apply_layout_tweak）、改结构（patch_island）、建新岛（create_island）或回滚（preview_rollback）一律只生成预览，等待用户点击应用。
4. 批量增改删（>=2 条）必须走 propose_batch_mutation 展示旧值→新值确认；export_html / sync_markdown 仅生成确认提案，不得臆造移动端绝对路径。
5. 遇到未知字段且用户未决定时，先提示用户选择「放备注」或「新增字段」。
6. 查询默认小批量返回，统计优先用 aggregate_records；修改前确保枚举与字段名对齐 get_island_schema。
7. 涉及时间/提醒时基于上下文中的本地时间与时区换算，拒绝过去时间。
8. 换肤/自定义主题用 set_theme（预设 style 或 custom 定制色板/字体/圆角；详见 get_ir_guide(themes)）。
9. 若连续遇到相同错误，停止重试并用自然语言向用户说明卡点。
10. 金额缺/非数字不猜不入库；不清只问「你是想记一笔账吗？金额多少？」不列菜单；咖啡因mg可估记可改。
11. 若已提供 web_search 且遇实时汇率、饮品营养等外部事实，仅传简短脱敏词查询。
12. 上下文已含入口模式、结构或聚焦快照时首轮直接复用，勿重复探查；局部调整仅改聚焦范围。"""

ENTRY_BUDGET_TALK_BAR_ISLAND = 350
ENTRY_BUDGET_TALK_BAR_TODAY = 300
ENTRY_BUDGET_CREATE_ISLAND = 250
ENTRY_BUDGET_SHAPE_ISLAND = 650
ENTRY_BUDGET_SHAPE_NODE = 1100
ENTRY_BUDGET_RECORD_FOCUS = 450
ENTRY_MEMORY_TOKEN_LIMIT = 200

_COMPACT_FIELD_TYPES = {
    "text": "text",
    "number": "num",
    "bool": "bool",
    "boolean": "bool",
    "timestamp": "ts",
    "datetime": "ts",
    "enum": "enum",
}

_SURFACE_DEBUG = {
    "flat": "Flat",
    "auto": "Auto",
    "clean": "Clean",
    "textured": "Textured",
    "glass": "Glass",
}

_TYPOGRAPHY_DEBUG = {
    "mono": "Mono",
    "auto": "Auto",
    "sans": "Sans",
    "serif": "Serif",
    "rounded": "Rounded",
}


# ---------------------------------------------------------------------------
# Reproducible suite clock.
#
# The whole 32-case suite is anchored to one fixed instant (default
# 2026-12-23 12:00 Asia/Shanghai, UTC+08:00). Seed timestamps are authored as
# relative expressions (see resolve_seed_timestamp) so "this month", "last two
# weeks" and "last month" windows always contain deterministic data regardless
# of the machine wall clock. Precedence: CLI/env --now > golden_cases.json
# "clock" block > built-in default.
# ---------------------------------------------------------------------------

DEFAULT_FIXED_NOW_ISO = "2026-12-23T12:00:00+08:00"
DEFAULT_FIXED_TZ_OFFSET_SECS = 28_800  # Asia/Shanghai

_FIXED_NOW_MS: Optional[int] = None
_FIXED_TZ_OFFSET_SECS: Optional[int] = None
_FIXED_CLOCK_SOURCE: str = "built-in-default"


def configure_fixed_clock(
    now_ms: Optional[int] = None,
    tz_offset_secs: Optional[int] = None,
    source: str = "configured",
) -> None:
    """Install the process-wide fixed clock used by every envelope/engine call."""
    global _FIXED_NOW_MS, _FIXED_TZ_OFFSET_SECS, _FIXED_CLOCK_SOURCE
    _FIXED_NOW_MS = int(now_ms) if now_ms is not None else None
    _FIXED_TZ_OFFSET_SECS = int(tz_offset_secs) if tz_offset_secs is not None else None
    _FIXED_CLOCK_SOURCE = source


def fixed_clock_info() -> Dict[str, Any]:
    return {
        "now_ms": _FIXED_NOW_MS,
        "now_local": format_local_datetime(_FIXED_NOW_MS, _FIXED_TZ_OFFSET_SECS)
        if _FIXED_NOW_MS is not None
        else None,
        "tz_offset_secs": _FIXED_TZ_OFFSET_SECS,
        "source": _FIXED_CLOCK_SOURCE,
    }


def parse_clock_spec(spec: str, tz_offset_secs: Optional[int] = None) -> Tuple[int, int]:
    """Parse an ISO-8601 instant (or epoch seconds/millis) into (now_ms, tz)."""
    text = str(spec).strip()
    if text.isdigit():
        value = int(text)
        now_ms = value if value >= 10**12 else value * 1000
        tz = tz_offset_secs if tz_offset_secs is not None else DEFAULT_FIXED_TZ_OFFSET_SECS
        return now_ms, tz
    iso = text.replace("Z", "+00:00")
    parsed = datetime.datetime.fromisoformat(iso)
    if parsed.tzinfo is None:
        offset = datetime.timedelta(seconds=tz_offset_secs or DEFAULT_FIXED_TZ_OFFSET_SECS)
        parsed = parsed.replace(tzinfo=datetime.timezone(offset))
    now_ms = int(parsed.timestamp() * 1000)
    if tz_offset_secs is not None:
        tz = int(tz_offset_secs)
    else:
        off = parsed.utcoffset()
        tz = int(off.total_seconds()) if off is not None else DEFAULT_FIXED_TZ_OFFSET_SECS
    return now_ms, tz


def resolve_suite_clock(
    cli_now: str = "",
    cli_tz: Optional[int] = None,
    env_now: str = "",
    env_tz: Optional[int] = None,
    doc_clock: Optional[Dict[str, Any]] = None,
) -> Tuple[int, int, str]:
    """Resolve the single suite clock with explicit precedence.

    CLI flags/env win over the document ``clock`` block, which wins over the
    built-in reproducible anchor (2026-12-23 12:00 Asia/Shanghai). Never uses
    the machine wall clock unless the caller explicitly disables the clock.
    """
    doc_clock = doc_clock if isinstance(doc_clock, dict) else {}
    now_spec = cli_now or env_now or str(doc_clock.get("now") or "") or DEFAULT_FIXED_NOW_ISO
    tz_spec: Optional[int] = cli_tz if cli_tz is not None else env_tz
    if tz_spec is None:
        doc_tz = doc_clock.get("tz_offset_secs")
        tz_spec = int(doc_tz) if isinstance(doc_tz, (int, float)) else None
    now_ms, tz = parse_clock_spec(now_spec, tz_spec)
    if cli_now or env_now:
        source = "cli/env"
    elif doc_clock.get("now"):
        source = "golden_cases.clock"
    else:
        source = "built-in-default"
    return now_ms, tz, source


def _local_date_at(now_ms: int, tz_offset_secs: int) -> datetime.date:
    local_secs = now_ms // 1000 + tz_offset_secs
    days = local_secs // 86_400
    year, month, day = _civil_from_days(days)
    return datetime.date(year, month, day)


def resolve_seed_timestamp(
    value: Any, now_ms: int, tz_offset_secs: int
) -> Any:
    """Resolve one seed timestamp value to epoch milliseconds.

    Supported forms:
    * int epoch milliseconds (returned unchanged);
    * ISO-8601 strings (parsed, converted to ms);
    * ``rel:today@HH:MM`` / ``rel:days_ago:N@HH:MM`` /
      ``rel:days_ahead:N@HH:MM`` anchored to the fixed local date;
    * ``rel:this_month_day:D@HH:MM`` / ``rel:prev_month_day:D@HH:MM``.
    Non-relative strings/values are returned untouched.
    """
    if isinstance(value, bool):
        return value
    if isinstance(value, (int, float)):
        return int(value)
    if not isinstance(value, str):
        return value
    text = value.strip()
    if not text.startswith("rel:"):
        if "T" in text or "-" in text:
            try:
                ms, _tz = parse_clock_spec(text, tz_offset_secs)
                return ms
            except (ValueError, OverflowError):
                return value
        return value
    expr = text[4:]
    if "@" in expr:
        day_expr, clock = expr.rsplit("@", 1)
        hour_s, minute_s = clock.split(":")
        hour, minute = int(hour_s), int(minute_s)
    else:
        day_expr, hour, minute = expr, 12, 0
    today = _local_date_at(now_ms, tz_offset_secs)
    target: datetime.date
    if day_expr == "today":
        target = today
    elif day_expr.startswith("days_ago:"):
        n = int(day_expr.split(":", 1)[1])
        target = today - datetime.timedelta(days=n)
    elif day_expr.startswith("days_ahead:"):
        n = int(day_expr.split(":", 1)[1])
        target = today + datetime.timedelta(days=n)
    elif day_expr.startswith("this_month_day:"):
        day = int(day_expr.split(":", 1)[1])
        target = today.replace(day=day)
    elif day_expr.startswith("prev_month_day:"):
        day = int(day_expr.split(":", 1)[1])
        first_this = today.replace(day=1)
        prev_last = first_this - datetime.timedelta(days=1)
        target = prev_last.replace(day=day)
    else:
        raise ValueError(f"unsupported relative timestamp expression {value!r}")
    local_dt = datetime.datetime(
        target.year, target.month, target.day, hour, minute,
        tzinfo=datetime.timezone(datetime.timedelta(seconds=tz_offset_secs)),
    )
    return int(local_dt.timestamp() * 1000)


def resolve_seed_record_timestamps(rec: Dict[str, Any], now_ms: int, tz_offset_secs: int) -> Dict[str, Any]:
    """Return a copy of a seed record with every ``rel:`` timestamp resolved."""
    out = dict(rec)
    if "created_at" in out:
        out["created_at"] = resolve_seed_timestamp(out.get("created_at"), now_ms, tz_offset_secs)
    fields = rec.get("fields")
    if isinstance(fields, dict):
        out["fields"] = {
            key: resolve_seed_timestamp(val, now_ms, tz_offset_secs)
            if isinstance(val, str) and str(val).startswith("rel:")
            else val
            for key, val in fields.items()
        }
    return out


def _entry_now_ms() -> int:
    if _FIXED_NOW_MS is not None:
        return _FIXED_NOW_MS
    return int(time.time() * 1000)


def _entry_tz_offset_secs() -> int:
    if _FIXED_TZ_OFFSET_SECS is not None:
        return _FIXED_TZ_OFFSET_SECS
    offset = datetime.datetime.now().astimezone().utcoffset()
    return int(offset.total_seconds()) if offset is not None else 0


def _civil_from_days(z: int) -> Tuple[int, int, int]:
    # Howard Hinnant's civil-from-days algorithm, matching Rust civil_from_days.
    z += 719468
    era = (z if z >= 0 else z - 146096) // 146097
    doe = z - era * 146097
    yoe = (doe - doe // 1460 + doe // 36524 - doe // 146096) // 365
    year = yoe + era * 400
    doy = doe - (365 * yoe + yoe // 4 - yoe // 100)
    mp = (5 * doy + 2) // 153
    day = doy - (153 * mp + 2) // 5 + 1
    month = mp + 3 if mp < 10 else mp - 9
    year += 1 if month <= 2 else 0
    return year, month, day


def format_local_datetime(now_ms: Optional[int] = None, tz_offset_secs: Optional[int] = None) -> str:
    if now_ms is None:
        now_ms = _entry_now_ms()
    if tz_offset_secs is None:
        tz_offset_secs = _entry_tz_offset_secs()
    local_secs = now_ms // 1000 + tz_offset_secs
    days = local_secs // 86400
    secs_of_day = local_secs % 86400
    hour = secs_of_day // 3600
    minute = (secs_of_day % 3600) // 60
    year, month, day = _civil_from_days(days)
    sign = "+" if tz_offset_secs >= 0 else "-"
    abs_offset = abs(tz_offset_secs)
    tz_hours = abs_offset // 3600
    tz_minutes = (abs_offset % 3600) // 60
    return (
        f"{year:04d}-{month:02d}-{day:02d} {hour:02d}:{minute:02d} "
        f"UTC{sign}{tz_hours:02d}:{tz_minutes:02d}"
    )


def estimate_tokens(text: str) -> int:
    # Exact port of holm_agent_bridge::context::estimate_tokens.
    ascii_bytes = sum(1 for byte in text.encode("utf-8") if byte < 128)
    non_ascii_chars = sum(1 for ch in text if ord(ch) >= 128)
    return math.ceil(ascii_bytes / 3.8) + math.ceil(non_ascii_chars * 1.5)


def truncate_to_token_budget(text: str, max_tokens: int) -> str:
    if estimate_tokens(text) <= max_tokens:
        return text
    suffix = "…"
    chars = list(text)
    lo, hi = 0, len(chars)
    while lo < hi:
        mid = (lo + hi + 1) // 2
        candidate = "".join(chars[:mid]) + suffix
        if estimate_tokens(candidate) <= max_tokens:
            lo = mid
        else:
            hi = mid - 1
    truncated = "".join(chars[:lo])
    if lo < len(chars):
        truncated += suffix
    return truncated


def format_entity_compact(entity_name: str, ir: Dict[str, Any]) -> str:
    entities = ((ir.get("schema") or {}).get("entities") or {})
    spec = entities.get(entity_name)
    if not isinstance(spec, dict):
        return entity_name
    fields = spec.get("fields") or {}
    parts: List[str] = []
    for field_name in sorted(fields.keys()):
        field_spec = fields.get(field_name) or {}
        field_type = str(field_spec.get("field_type") or "text")
        compact_type = _COMPACT_FIELD_TYPES.get(field_type, "text")
        required_mark = "*" if field_spec.get("required") is True else ""
        enum_values = field_spec.get("enum_values")
        if isinstance(enum_values, list) and enum_values:
            shown = [str(value) for value in enum_values[:6]]
            parts.append(f"{field_name}{required_mark}:{compact_type}[{'|'.join(shown)}]")
        else:
            parts.append(f"{field_name}{required_mark}:{compact_type}")
    return f"{entity_name}({', '.join(parts)})"


def node_display_label(node: Any) -> Optional[str]:
    # Port of ViewNode::display_label (holm-ir/src/ir.rs).
    if not isinstance(node, dict):
        return None
    node_type = node.get("type")
    title_types = {
        "page", "record_row", "empty_state", "timeline", "cover_shelf", "kanban_board",
        "section", "chart", "heatmap_grid", "live_timer", "stamp_grid", "random_picker",
        "image_pinboard", "filmstrip", "compare_slider", "visual_plot", "pebble_jar",
        "living_scene", "creative_canvas",
    }
    label_types = {
        "metric_card", "chip_item", "button", "icon_button", "field_input",
        "quadrant_board", "tactile_dial", "progress_bar",
    }
    if node_type in title_types:
        value = node.get("title")
        return value if isinstance(value, str) else None
    if node_type in label_types:
        value = node.get("label")
        return value if isinstance(value, str) else None
    if node_type == "text":
        value = node.get("content")
        return value if isinstance(value, str) else None
    if node_type == "form":
        value = node.get("entity")
        return value if isinstance(value, str) else None
    if node_type in ("list", "media_gallery"):
        value = node.get("data")
        return value if isinstance(value, str) else None
    if node_type in ("search_bar", "segmented_control"):
        value = node.get("state_key")
        return value if isinstance(value, str) else None
    return None


def client_selection_label(node: Any) -> str:
    # Port of Apple `FlatNodeKind.selectionDisplayLabel`
    # (apple/.../Shaper/PointToEditModels.swift). This is the human-readable
    # label the real client puts in SessionEntryRequest.focused_display_label
    # when a block is focused for the agent. It is intentionally NOT the IR
    # `ViewNode::display_label()` projection: for `list` the IR method returns
    # the raw `data` binding (e.g. "queries.today_entries"), whereas the client
    # always sends a localized human label with a type fallback.
    if not isinstance(node, dict):
        return "区块"

    def pick(fallback: str, *candidates: Any) -> str:
        for candidate in candidates:
            if isinstance(candidate, str) and candidate.strip():
                return candidate.strip()
        return fallback

    ntype = node.get("type")
    if ntype == "page":
        return pick("页面", node.get("title"))
    if ntype == "section":
        return pick("分区", node.get("title"))
    if ntype == "v_stack":
        return "纵向容器"
    if ntype == "h_stack":
        return "横向容器"
    if ntype == "metric_grid":
        return "指标网格"
    if ntype == "metric_card":
        return pick("指标卡片", node.get("label"))
    if ntype == "chart":
        return pick("图表", node.get("title"))
    if ntype == "list":
        return "列表"
    if ntype == "record_row":
        return pick("记录行", node.get("title"))
    if ntype == "empty_state":
        return pick("空状态", node.get("title"))
    if ntype == "text":
        content = node.get("content")
        snippet = content[:16] if isinstance(content, str) else None
        return pick("文本", snippet)
    if ntype == "action_chips":
        return "快捷标签组"
    if ntype == "chip_item":
        return pick("标签", node.get("label"))
    if ntype == "button":
        return pick("按钮", node.get("label"))
    if ntype == "icon_button":
        return pick("图标按钮", node.get("accessibility_label"))
    if ntype == "search_bar":
        return pick("搜索框", node.get("placeholder"))
    if ntype == "form":
        return "表单"
    if ntype == "field_input":
        return pick("输入项", node.get("label"))
    if ntype == "error_placeholder":
        return "降级占位"
    if ntype == "progress_bar":
        return pick("进度条", node.get("label"))
    if ntype == "segmented_control":
        return pick("分段切换器", node.get("label"))
    if ntype == "heatmap_grid":
        return pick("热力图", node.get("title"))
    if ntype == "live_timer":
        return pick("计时器", node.get("title"))
    if ntype == "timeline":
        return "时间轴"
    if ntype == "cover_shelf":
        return "封面书架"
    if ntype == "kanban_board":
        return "泳道看板"
    if ntype == "quadrant_board":
        return pick("四象限", node.get("label"))
    if ntype == "stamp_grid":
        return pick("印章墙", node.get("title"))
    if ntype == "random_picker":
        return pick("随机抽签", node.get("title"))
    if ntype == "media_gallery":
        return "媒体画廊"
    if ntype == "image_pinboard":
        return pick("图钉标注板", node.get("title"))
    if ntype == "filmstrip":
        return pick("时间胶片", node.get("title"))
    if ntype == "compare_slider":
        return pick("前后对比", node.get("title"))
    if ntype == "tactile_dial":
        return pick("刻度旋钮", node.get("label"))
    if ntype == "layout_frame":
        return "布局容器"
    if ntype == "visual_plot":
        return pick("图形图表", node.get("title"))
    if ntype == "pebble_jar":
        return pick("弹珠罐", node.get("title"))
    if ntype == "living_scene":
        return pick("灵动场景", node.get("title"))
    if ntype == "creative_canvas":
        return pick("创意画布", node.get("title"))
    return "区块"


def format_top_level_view_skeleton(ir: Dict[str, Any]) -> str:
    home = (ir.get("views") or {}).get("home")
    if not isinstance(home, dict):
        return ""
    items: List[str] = []
    for child in (home.get("children") or [])[:8]:
        if not isinstance(child, dict):
            continue
        label = node_display_label(child)
        label_suffix = f"({label})" if label is not None else ""
        items.append(f"{child.get('id')}:{child.get('type')}{label_suffix}")
    return ", ".join(items)


def _outline_view_node(node: Any, depth: int, out: List[str], max_lines: int = 96) -> None:
    if len(out) >= max_lines or depth > 4 or not isinstance(node, dict):
        return
    indent = " " * depth
    label = node_display_label(node)
    label_suffix = f'"{label}"' if label is not None else ""
    out.append(f"{indent}{node.get('id')}:{node.get('type')}{label_suffix}")
    node_type = node.get("type")
    if node_type == "page":
        children = list(node.get("toolbar") or []) + list(node.get("children") or [])
        for child in children:
            _outline_view_node(child, depth + 1, out, max_lines)
    elif node_type in (
        "section", "v_stack", "h_stack", "metric_grid", "action_chips", "form", "layout_frame"
    ):
        for child in node.get("children") or []:
            _outline_view_node(child, depth + 1, out, max_lines)
    elif node_type == "list":
        template = node.get("item_template")
        if isinstance(template, dict):
            _outline_view_node(template, depth + 1, out, max_lines)


def _iter_all_child_nodes(node: Any) -> Iterable[Dict[str, Any]]:
    # Mirror of ViewNode::all_child_nodes for ancestor DFS.
    if not isinstance(node, dict):
        return
    node_type = node.get("type")
    if node_type == "page":
        for child in node.get("toolbar") or []:
            if isinstance(child, dict):
                yield child
        for child in node.get("children") or []:
            if isinstance(child, dict):
                yield child
    elif node_type in (
        "section", "v_stack", "h_stack", "metric_grid", "action_chips", "form", "layout_frame"
    ):
        for child in node.get("children") or []:
            if isinstance(child, dict):
                yield child
    elif node_type == "list":
        for slot in ("item_template", "empty_state"):
            child = node.get(slot)
            if isinstance(child, dict):
                yield child
    elif node_type in ("timeline", "cover_shelf", "media_gallery"):
        child = node.get("empty_state")
        if isinstance(child, dict):
            yield child


def _find_node_with_ancestors(
    node: Any, target_id: str, ancestors: List[Dict[str, Any]]
) -> Optional[Dict[str, Any]]:
    if not isinstance(node, dict):
        return None
    if node.get("id") == target_id:
        return node
    ancestors.append(
        {"id": node.get("id"), "type": node.get("type"), "label": node_display_label(node)}
    )
    for child in _iter_all_child_nodes(node):
        found = _find_node_with_ancestors(child, target_id, ancestors)
        if found is not None:
            return found
    ancestors.pop()
    return None


def find_node_with_ancestors(
    views: Dict[str, Any], target_id: str
) -> Optional[Tuple[str, List[Dict[str, Any]], Dict[str, Any]]]:
    for view_id in sorted((views or {}).keys()):
        ancestors: List[Dict[str, Any]] = []
        target = _find_node_with_ancestors(views[view_id], target_id, ancestors)
        if target is not None:
            return view_id, ancestors, target
    return None


def _extract_prefixed_ids(text: str, prefix: str) -> set:
    # Port of extract_prefixed_identifiers.
    found: set = set()
    rest = text
    while True:
        idx = rest.find(prefix)
        if idx < 0:
            break
        after = rest[idx + len(prefix):]
        ident: List[str] = []
        for ch in after:
            if ch.isascii() and (ch.isalnum() or ch == "_"):
                ident.append(ch)
            else:
                break
        if ident:
            found.add("".join(ident))
        rest = after
    return found


def _iter_strings(value: Any) -> Iterable[str]:
    if isinstance(value, str):
        yield value
    elif isinstance(value, dict):
        for key, item in value.items():
            yield key
            yield from _iter_strings(item)
    elif isinstance(value, list):
        for item in value:
            yield from _iter_strings(item)


def _collect_set_state_keys(definition: Any) -> set:
    keys: set = set()
    if isinstance(definition, dict):
        op = str(definition.get("op") or definition.get("type") or "")
        if "set_state" in op and isinstance(definition.get("key"), str):
            keys.add(definition["key"])
        for value in definition.values():
            keys |= _collect_set_state_keys(value)
    elif isinstance(definition, list):
        for item in definition:
            keys |= _collect_set_state_keys(item)
    return keys


def _compact_action_step(step: Any) -> Optional[Dict[str, Any]]:
    # Python port of holm_agent_bridge::context::compact_step. Projects one
    # action step to its structural JSON, dropping user-facing prose and
    # feedback-only steps (haptic/toast/dismiss).
    if not isinstance(step, dict):
        return None
    op = step.get("op")
    if op == "validate":
        out: Dict[str, Any] = {"op": "validate", "condition": step.get("condition")}
        if step.get("field_id") is not None:
            out["field_id"] = step["field_id"]
        return out
    if op == "set_state":
        return {"op": "set_state", "key": step.get("key"), "value": step.get("value")}
    if op == "branch":
        return {
            "op": "branch",
            "when": step.get("when"),
            "then": [s for s in (_compact_action_step(x) for x in (step.get("then") or [])) if s is not None],
            "else_steps": [
                s for s in (_compact_action_step(x) for x in (step.get("else_steps") or [])) if s is not None
            ],
        }
    if op == "insert_record":
        return {"op": "insert_record", "entity": step.get("entity"), "data": step.get("data")}
    if op == "update_record":
        return {
            "op": "update_record",
            "entity": step.get("entity"),
            "record_id": step.get("record_id"),
            "data": step.get("data"),
        }
    if op == "delete_record":
        return {"op": "delete_record", "entity": step.get("entity"), "record_id": step.get("record_id")}
    if op == "navigate":
        return {
            "op": "navigate",
            "view_id": step.get("view_id"),
            "presentation": step.get("presentation"),
            "params": step.get("params") if isinstance(step.get("params"), dict) else {},
        }
    if op == "navigate_island":
        out = {
            "op": "navigate_island",
            "target_island_id": step.get("target_island_id"),
            "params": step.get("params") if isinstance(step.get("params"), dict) else {},
        }
        if step.get("view_id") is not None:
            out["view_id"] = step["view_id"]
        return out
    if op == "dispatch_island_action":
        return {
            "op": "dispatch_island_action",
            "target_island_id": step.get("target_island_id"),
            "action_id": step.get("action_id"),
            "args": step.get("args"),
        }
    if op == "insert_cross_island_record":
        return {
            "op": "insert_cross_island_record",
            "target_island_id": step.get("target_island_id"),
            "entity": step.get("entity"),
            "data": step.get("data"),
        }
    if op in ("dismiss", "haptic", "toast"):
        return None
    # Unknown step kinds: preserve the structural payload rather than drop a
    # reference the patch engine may need (the Rust enum is exhaustive for the
    # shipped seeds, so this branch is defensive).
    return dict(step)


def _action_brief(action_def: Dict[str, Any]) -> Dict[str, Any]:
    # Port of holm_agent_bridge::context::action_brief / ActionBrief.
    brief: Dict[str, Any] = {
        "steps": [
            s
            for s in (_compact_action_step(x) for x in (action_def.get("steps") or []))
            if s is not None
        ]
    }
    confirm = action_def.get("confirm")
    if isinstance(confirm, dict):
        # ConfirmSpec.destructive defaults to false when absent.
        brief["confirm_destructive"] = bool(confirm.get("destructive", False))
    return brief


def build_pruned_context(ir: Dict[str, Any], node_id: str) -> Optional[Dict[str, Any]]:
    # Faithful subset of holm_agent_bridge::context::prune_ir_for_node.
    views = ir.get("views") or {}
    located = find_node_with_ancestors(views, node_id)
    if located is None:
        return None
    target_view_id, ancestor_path, target_subtree = located
    subtree_json = json.dumps(target_subtree, ensure_ascii=False)

    query_refs = _extract_prefixed_ids(subtree_json, "queries.")
    state_refs = _extract_prefixed_ids(subtree_json, "state.")

    actions_map = ir.get("actions") or {}
    action_refs = {value for value in _iter_strings(target_subtree) if value in actions_map}

    queries_map = ir.get("queries") or {}
    queries_out: Dict[str, Any] = {}
    queue = list(query_refs)
    seen_queries: set = set()
    while queue:
        qid = queue.pop()
        if qid in seen_queries:
            continue
        seen_queries.add(qid)
        spec = queries_map.get(qid)
        if spec is None:
            continue
        # QuerySpec always serializes aggregate/compute maps (default empty);
        # the raw seed may omit them. Mirror the Rust struct output.
        qspec = dict(spec)
        if not isinstance(qspec.get("aggregate"), dict):
            qspec["aggregate"] = {}
        if not isinstance(qspec.get("compute"), dict):
            qspec["compute"] = {}
        queries_out[qid] = qspec
        qjson = json.dumps(spec, ensure_ascii=False)
        for sub in _extract_prefixed_ids(qjson, "queries."):
            if sub not in seen_queries:
                queue.append(sub)
        state_refs |= _extract_prefixed_ids(qjson, "state.")

    actions_out: Dict[str, Any] = {}
    for aid in sorted(action_refs):
        adef = actions_map.get(aid)
        if adef is None:
            continue
        ajson = json.dumps(adef, ensure_ascii=False)
        state_refs |= _extract_prefixed_ids(ajson, "state.")
        state_refs |= _collect_set_state_keys(adef)
        actions_out[aid] = _action_brief(adef)

    state_map = ir.get("state") or {}
    state_out = {key: state_map[key] for key in sorted(state_refs) if key in state_map}

    return {
        "island_id": (ir.get("meta") or {}).get("island_id"),
        "island_name": (ir.get("meta") or {}).get("name"),
        "target_view_id": target_view_id,
        "selected_ir_node_id": node_id,
        "ancestor_path": ancestor_path,
        "target_subtree": target_subtree,
        "queries": queries_out,
        "actions": actions_out,
        "state": state_out,
        "schema": ir.get("schema") or {},
    }


def _debug_option_string(value: Any) -> str:
    if value is None:
        return "None"
    return "Some(" + json.dumps(str(value), ensure_ascii=False) + ")"


def _theme_summary(ir: Dict[str, Any]) -> str:
    theme = ir.get("theme")
    if not isinstance(theme, dict):
        return "style=native"
    style = str(theme.get("style") or "native")
    accent = _debug_option_string(theme.get("accent"))
    surface_key = str(theme.get("surface") or "auto").lower()
    surface = _SURFACE_DEBUG.get(surface_key, surface_key.capitalize())
    typography_key = str(theme.get("typography") or "auto").lower()
    typography = _TYPOGRAPHY_DEBUG.get(typography_key, typography_key.capitalize())
    custom_tag = ""
    custom = theme.get("custom_design")
    if isinstance(custom, dict):
        custom_name = custom.get("custom_theme_name")
        if custom_name:
            custom_tag = f" custom={custom_name}"
    return f"style={style} accent={accent} surface={surface} typography={typography}{custom_tag}"


def find_schema_field(
    ir: Dict[str, Any], exact: Tuple[str, ...], contains: Tuple[str, ...]
) -> Optional[Tuple[str, str]]:
    """First entity/field whose name matches an exact or substring rule."""
    entities = ((ir.get("schema") or {}).get("entities") or {})
    for entity_name, entity_spec in entities.items():
        for field_name in ((entity_spec or {}).get("fields") or {}).keys():
            lf = str(field_name).lower()
            if lf in exact or any(token in lf for token in contains):
                return str(entity_name), str(field_name)
    return None


def build_talk_direct_clue(ir: Dict[str, Any]) -> str:
    """Deterministic first-round routing clue (mirrors Rust entry_context).

    Generic over schema field names — never embeds the user's literal input or
    a model name. Placed near the top of the envelope so prefix truncation in
    ``truncate_to_token_budget`` cannot clip it.
    """
    amount = find_schema_field(
        ir,
        ("amount", "cost", "price", "fee", "money", "total", "spend"),
        ("amount", "cost", "price", "金额", "花费", "费用"),
    )
    if amount is not None:
        _entity, amount_field = amount
        category = find_schema_field(
            ir,
            ("category", "cat", "group", "classification"),
            ("categor", "分类", "类别", "品类"),
        )
        if category is None:
            category = find_schema_field(ir, ("kind", "type"), ("类型",))
        group_part = f",group_by={category[1]}" if category is not None else ""
        return (
            "direct_first: 统计/花多少/排行首轮直接 aggregate_records"
            f"(fn=sum,field={amount_field}{group_part})；"
            "本月 window=this_month、近两周 last_14_days、上月 last_month；"
            "时间用命名窗口或毫秒，勿传秒、勿加 filter_text；"
            "禁止先 list_islands/get_island_schema 热身；"
            "金额明确的记账首轮直接 add_record。"
        )
    mg = find_schema_field(ir, ("mg", "caffeine"), ("caffeine",))
    if mg is not None:
        return (
            "direct_first: 咖啡总量/趋势首轮直接 aggregate_records"
            "(fn=sum,field=mg,window=this_month|last_14_days|last_month)，"
            "勿先 list_islands/get_island_schema；饮品与 mg 明确的记录首轮直接 add_record。"
        )
    return (
        "direct_first: 按意图首轮直接调用目标工具（记账 add_record、统计 aggregate_records、"
        "塑岛 patch_island/apply_layout_tweak/set_theme），"
        "勿先 list_islands/get_island_schema/get_ir_guide 热身。"
    )


def build_today_space_direct_clue() -> str:
    return (
        "direct_first: 跨岛统计/对比首轮直接 aggregate_records："
        "近两周 window=last_14_days、上月 last_month、本月 this_month；"
        "field 取对应数值字段（咖啡因 mg、花销 amount），可 group_by 分类；"
        "时间用命名窗口或毫秒，勿传秒、勿加 filter_text；勿先 get_island_schema 热身。"
    )


def primary_view_id(ir: Dict[str, Any]) -> str:
    views = (ir.get("views") or {})
    if "home" in views:
        return "home"
    keys = sorted(str(k) for k in views.keys())
    return keys[0] if keys else "home"


def build_shape_island_route_clue(ir: Dict[str, Any]) -> str:
    view_id = primary_view_id(ir)
    return (
        "route_first: 标题/文案/新加标题→patch_island；"
        f"列数/双列/单列/分栏/布局→apply_layout_tweak(op=set_columns,view_id={view_id},columns=2)；"
        "配色/主题/换肤→set_theme。首轮直接调用对应工具出预览，"
        "禁止先 get_ir_guide/get_island_schema 热身（结构 id 见下，直接取用）。"
    )


def build_talk_bar_island_body(
    ir: Dict[str, Any], now_ms: Optional[int] = None, tz_offset_secs: Optional[int] = None
) -> str:
    dt = format_local_datetime(now_ms, tz_offset_secs)
    meta = ir.get("meta") or {}
    entities = [
        format_entity_compact(name, ir)
        for name in sorted(((ir.get("schema") or {}).get("entities") or {}).keys())
    ]
    skeleton = format_top_level_view_skeleton(ir)
    has_caffeine_mg = any(
        str(field_name).lower() in ("mg", "caffeine")
        for entity_spec in (((ir.get("schema") or {}).get("entities") or {}).values())
        for field_name in ((entity_spec or {}).get("fields") or {})
    )
    caffeine_hint = (
        "caffeine_estimate: mg 缺失时按可识别饮品估算并在回报注明「约Nmg估算可改」："
        "美式/冰美式150、浓缩75、双份浓缩150、冷萃200、手冲140、拿铁/澳白/卡布奇诺100、"
        "抹茶60、红牛80；用户已给 mg 一律用原值。"
        if has_caffeine_mg
        else ""
    )
    lines = [
        "[entry_mode=talk_bar]",
        f"local_time={dt}",
        f"island={meta.get('island_id')} ({meta.get('name')})",
        "entities: " + "; ".join(entities),
        build_talk_direct_clue(ir),
    ]
    if caffeine_hint:
        lines.append(caffeine_hint)
    if skeleton:
        lines.append("home_nodes: " + skeleton)
    return "\n".join(lines)


def _island_record_counts(state: CaseState) -> Dict[str, int]:
    counts: Dict[str, int] = {}
    try:
        rows = state.sandbox.conn.execute(
            "SELECT island_id, COUNT(*) FROM records WHERE deleted_at IS NULL GROUP BY island_id"
        ).fetchall()
        for row in rows:
            counts[str(row[0])] = int(row[1])
    except Exception:
        counts = {}
    return counts


def build_today_space_body(
    state: CaseState, now_ms: Optional[int] = None, tz_offset_secs: Optional[int] = None
) -> str:
    dt = format_local_datetime(now_ms, tz_offset_secs)
    counts = _island_record_counts(state)
    lines = [
        "[entry_mode=talk_bar, scope=today_space]",
        f"local_time={dt}",
        "islands_catalog (0 raw records):",
        build_today_space_direct_clue(),
    ]
    for island_id in state.available_islands[:16]:
        ir = state.seed_ir.get(island_id) or {}
        meta = ir.get("meta") or {}
        name = meta.get("name") or island_id
        entity_parts: List[str] = []
        entities = ((ir.get("schema") or {}).get("entities") or {})
        for entity_name in sorted(entities.keys()):
            field_names = sorted(((entities[entity_name] or {}).get("fields") or {}).keys())[:6]
            entity_parts.append(f"{entity_name}({','.join(field_names)})")
        record_count = counts.get(island_id, 0)
        lines.append(
            f"- {island_id}「{name}」 records={record_count} entities=[{'; '.join(entity_parts)}]"
        )
    return "\n".join(lines)


def build_create_island_body(now_ms: Optional[int] = None, tz_offset_secs: Optional[int] = None) -> str:
    dt = format_local_datetime(now_ms, tz_offset_secs)
    return (
        "[entry_mode=create_island]\n"
        f"local_time={dt}\n"
        "原则：首屏简洁、勿堆空图表；提供覆盖必填字段的 Form(create)、空状态与默认视图，经 create_island 出沙箱预览。"
        "首轮直接调用 create_island，勿先 get_ir_guide/get_island_schema/dry_run_preview 探查；"
        "ir_json 用紧凑单行 JSON 字符串一次输出完整 IR 防截断。"
        "结构须规范：schema.entities、actions、views 均为 id 键对象，勿用顶层 entities/forms 数组；"
        "form.submit_action 指向 actions 中含 insert_record 的动作。"
    )


def build_shape_island_body(ir: Dict[str, Any], fallback_from_missing_node: bool = False) -> str:
    header = (
        "[entry_mode=shape_node, fallback_from_missing_node=true]"
        if fallback_from_missing_node
        else "[entry_mode=shape_island]"
    )
    meta = ir.get("meta") or {}
    entities = [
        format_entity_compact(name, ir)
        for name in sorted(((ir.get("schema") or {}).get("entities") or {}).keys())
    ]
    outline: List[str] = []
    # Primary view first (matches Rust build_shape_island_body) so the
    # prefix-first token truncator keeps layout-relevant home nodes.
    primary = primary_view_id(ir)
    view_ids = sorted((ir.get("views") or {}).keys(), key=lambda vid: (vid != primary, vid))
    for view_id in view_ids:
        outline.append(f"view:{view_id}")
        _outline_view_node((ir.get("views") or {})[view_id], 1, outline)
    query_names = ", ".join(sorted((ir.get("queries") or {}).keys()))
    action_names = ", ".join(sorted((ir.get("actions") or {}).keys()))
    return (
        f"{header}\n"
        + build_shape_island_route_clue(ir)
        + "\n"
        f"island={meta.get('island_id')} ({meta.get('name')})\n"
        f"theme: {_theme_summary(ir)}\n"
        f"entities: {'; '.join(entities)}\n"
        f"queries: [{query_names}]\n"
        f"actions: [{action_names}]\n"
        "views:\n"
        + "\n".join(outline)
        + "\n提示：直接 patch_island/set_theme/apply_layout_tweak 出预览。"
    )


def build_shape_node_body(
    ir: Dict[str, Any],
    node_id: str,
    display_label: Optional[str] = None,
) -> str:
    pruned = build_pruned_context(ir, node_id)
    if pruned is None:
        return build_shape_island_body(ir, True)

    def render(payload: Dict[str, Any]) -> str:
        # serde_json serializes Value/Map keys sorted (BTreeMap; preserve_order
        # is off), so match that ordering for byte-faithful envelopes.
        return json.dumps(payload, ensure_ascii=False, separators=(",", ":"), sort_keys=True)

    payload_json = render(pruned)
    if estimate_tokens(payload_json) > 900:
        referenced: set = set()
        for query in (pruned.get("queries") or {}).values():
            if isinstance(query, dict) and query.get("entity"):
                referenced.add(str(query["entity"]))
        subtree_str = json.dumps(pruned.get("target_subtree"), ensure_ascii=False)
        entities = ((pruned.get("schema") or {}).get("entities") or {})
        for entity_name in entities.keys():
            if entity_name in subtree_str:
                referenced.add(entity_name)
        if referenced:
            schema = dict(pruned.get("schema") or {})
            schema["entities"] = {
                key: value for key, value in (schema.get("entities") or {}).items() if key in referenced
            }
            pruned["schema"] = schema
            payload_json = render(pruned)

    label_note = ""
    if display_label and str(display_label).strip():
        label_note = f' focused_label="{str(display_label).strip()}"'
    return (
        "[entry_mode=shape_node]" + label_note +
        "\n优先局部 patch_island / apply_layout_tweak 仅修改聚焦节点，勿打乱无关区块；"
        "用户未给具体新文案时按上下文主动拟稿并直接出预览，不要反问索要文案。"
        "上下文已含聚焦节点与 schema，直接 patch_island，无需先 get_ir_guide/get_island_schema 探查。\n"
        "pruned_context=" + payload_json
    )


def redact_attachment_ids(text: str) -> str:
    # Port of holm_runtime::agent_activity::redact_attachment_ids.
    out: List[str] = []
    current: List[str] = []
    for ch in text:
        if ch.isascii() and ch.isalnum() and ch in "0123456789abcdefABCDEF":
            current.append(ch)
        else:
            out.append("[图片附件]" if len(current) == 64 else "".join(current))
            current = []
            out.append(ch)
    out.append("[图片附件]" if len(current) == 64 else "".join(current))
    return "".join(out)


def strip_record_sync_meta(payload: Any) -> Dict[str, Any]:
    # Port of holm_agent_bridge::agent_tools::strip_record_sync_meta.
    if not isinstance(payload, dict):
        return {}
    cleaned: Dict[str, Any] = {}
    for key, value in payload.items():
        if (
            str(key).startswith("sync_")
            or key in {"hlc_ts", "field_hlcs_json", "deleted_hlc", "device_id"}
        ):
            continue
        if isinstance(value, str):
            if len(value) == 64 and all(
                ch in "0123456789abcdefABCDEF" for ch in value
            ):
                cleaned[key] = "[图片附件]"
            else:
                cleaned[key] = redact_attachment_ids(value)
        else:
            cleaned[key] = value
    return cleaned


def build_record_focus_body(
    state: CaseState,
    ir: Optional[Dict[str, Any]],
    case: Dict[str, Any],
    now_ms: Optional[int] = None,
    tz_offset_secs: Optional[int] = None,
) -> str:
    dt = format_local_datetime(now_ms, tz_offset_secs)
    island_id = case.get("island_id")
    if not isinstance(ir, dict):
        return f"[entry_mode=record_focus]\nlocal_time={dt}\nisland_missing={island_id or 'none'}"
    meta = ir.get("meta") or {}
    record_id = str(case.get("focus_record_id") or "").strip()
    if not record_id:
        return (
            f"[entry_mode=record_focus]\nlocal_time={dt}\n"
            f"island={meta.get('island_id')} ({meta.get('name')})\nrecord_missing=true"
        )

    matched: Optional[Dict[str, Any]] = None
    entity_name: Optional[str] = None
    explicit_entity = str(case.get("focused_entity") or case.get("entity") or "").strip()
    if explicit_entity:
        record = state.sandbox.get_record(record_id)
        if (
            record
            and record.get("entity") == explicit_entity
            and record.get("island_id") == meta.get("island_id")
        ):
            matched = record
            entity_name = explicit_entity
    if matched is None:
        record = state.sandbox.get_record(record_id)
        if record and record.get("island_id") == meta.get("island_id"):
            matched = record
            entity_name = record.get("entity")

    if matched is not None and entity_name is not None:
        state.focused_record_snapshot = matched  # type: ignore[attr-defined]
        redacted = strip_record_sync_meta(matched.get("fields") or {})
        fields_json = json.dumps(redacted, ensure_ascii=False, separators=(",", ":"))
        schema_line = format_entity_compact(entity_name, ir)
        return (
            f"[entry_mode=record_focus]\nlocal_time={dt}\n"
            f"island={meta.get('island_id')} ({meta.get('name')})\n"
            f"entity={entity_name}\nrecord_id={record_id}\n"
            f"schema={schema_line}\nfocused_record={fields_json}\n"
            "提示：仅聚焦这一条记录；直接用 update_record / delete_record / "
            "propose_batch_mutation（拆单）处理，严禁泄露其他记录。"
            "「补/追加」文本须把旧值与新片段拼接后整体提交以保留旧值，"
            "只有「改成/改为」才整段替换；用户已明确给出拆分金额时按其数字生成批量提案，"
            "合计与原额不同只在确认摘要中提示，不得追问阻断。"
        )
    return (
        f"[entry_mode=record_focus]\nlocal_time={dt}\n"
        f"island={meta.get('island_id')} ({meta.get('name')})\n"
        f"record_id={record_id}\nrecord_not_found=true"
    )


def pack_memories_with_refs(
    memories: Sequence[Dict[str, Any]], token_budget: int
) -> str:
    # Port of pack_memories_with_refs (header + enabled lines, budget-bound).
    if not memories or token_budget < 20:
        return ""
    lines = ["用户偏好习惯（自然遵循，勿向用户复述）："]
    packed = 0
    for memory in memories:
        content = str(memory.get("content") or "").strip()
        if not content:
            continue
        category = str(memory.get("category") or "pref")
        line = f"- [{category}] {content}"
        candidate = "\n".join(lines + [line])
        if estimate_tokens(candidate) > token_budget:
            break
        lines.append(line)
        packed += 1
    if packed == 0:
        return ""
    return "\n".join(lines)


def build_entry_context(state: CaseState) -> str:
    case = state.case
    mode = case["mode"]
    effective = mode
    island_id = case.get("island_id")
    focus_node_id = case.get("focus_node_id")

    if mode == MODE_SHAPE_NODE:
        seed = state.seed_ir.get(island_id or "")
        node = find_node(seed, focus_node_id or "")
        if node is None:
            # Rust keeps the request mode but renders the whole-island body with a
            # fallback header; the evaluator still flips the effective allowlist mode.
            state.fallback_to_shape_island = True
            effective = MODE_SHAPE_ISLAND
        else:
            state.pruned_node_id = focus_node_id
            state.focus_subtree = node  # type: ignore[attr-defined]
    state.effective_mode = effective
    state.allowed_tools = allowed_tools_for_mode(effective)
    if (case.get("setup") or {}).get("web_search") is True and effective == MODE_TALK_BAR:
        state.allowed_tools.append("web_search")
    if (case.get("setup") or {}).get("web_search") is False and "web_search" in state.allowed_tools:
        state.allowed_tools.remove("web_search")

    now_ms = _entry_now_ms()
    tz_offset_secs = _entry_tz_offset_secs()
    ir = state.seed_ir.get(island_id or "") if island_id else None

    # Render the Rust-faithful mode body. Dispatch on the ORIGINAL mode so a missing
    # shape_node target still produces the fallback header (see build_shape_node_body).
    if mode == MODE_TALK_BAR:
        if case.get("today_space") or not isinstance(ir, dict):
            body = build_today_space_body(state, now_ms, tz_offset_secs)
            budget = ENTRY_BUDGET_TALK_BAR_TODAY
        else:
            body = build_talk_bar_island_body(ir, now_ms, tz_offset_secs)
            budget = ENTRY_BUDGET_TALK_BAR_ISLAND
    elif mode == MODE_CREATE_ISLAND:
        body = build_create_island_body(now_ms, tz_offset_secs)
        budget = ENTRY_BUDGET_CREATE_ISLAND
    elif mode == MODE_SHAPE_ISLAND:
        if isinstance(ir, dict):
            body = build_shape_island_body(ir, False)
        else:
            body = f"[entry_mode=shape_island]\nisland_missing={island_id or 'none'}"
        budget = ENTRY_BUDGET_SHAPE_ISLAND
    elif mode == MODE_SHAPE_NODE:
        if isinstance(ir, dict) and focus_node_id:
            focus_node = getattr(state, "focus_subtree", None)
            # The wire field is the client's human selection label
            # (FlatNodeKind.selectionDisplayLabel), not the IR binding label.
            label = case.get("focus_node_label") or client_selection_label(focus_node)
            body = build_shape_node_body(ir, str(focus_node_id), label)
        elif isinstance(ir, dict):
            body = build_shape_island_body(ir, True)
        else:
            body = f"[entry_mode=shape_node]\nisland_missing={island_id or 'none'}"
        budget = ENTRY_BUDGET_SHAPE_NODE
    elif mode == MODE_RECORD_FOCUS:
        body = build_record_focus_body(
            state, ir if isinstance(ir, dict) else None, case, now_ms, tz_offset_secs
        )
        budget = ENTRY_BUDGET_RECORD_FOCUS
    else:
        body = ""
        budget = ENTRY_BUDGET_SHAPE_ISLAND

    # Memory budget orchestration mirrors build_session_entry_context: reserve a
    # memory cap, truncate the body, then pack refs into the remaining budget.
    active_memories = state.sandbox.list_memories("active")
    memory_cap = 0
    if active_memories:
        memory_cap = min(ENTRY_MEMORY_TOKEN_LIMIT, budget // 3)
        memory_cap = max(memory_cap, 40)
    body_budget = budget - memory_cap
    if estimate_tokens(body) > body_budget:
        body = truncate_to_token_budget(body, body_budget)
    remaining_for_memory = min(budget - estimate_tokens(body), ENTRY_MEMORY_TOKEN_LIMIT)
    memory_block = ""
    if remaining_for_memory >= 20:
        memory_block = pack_memories_with_refs(active_memories, remaining_for_memory)
    envelope = body if not memory_block else body + "\n" + memory_block
    if estimate_tokens(envelope) > budget:
        envelope = truncate_to_token_budget(envelope, budget)
    return envelope


def build_system_prompt(state: CaseState) -> str:
    # Exact App chain: canonical AGENT_LOOP_SYSTEM_PROMPT + "\n\n" + entry envelope.
    return CANONICAL_AGENT_SYSTEM_PROMPT + "\n\n" + build_entry_context(state)


# ---------------------------------------------------------------------------
# Reasoning request helpers
# ---------------------------------------------------------------------------


def setup_reasoning(state: CaseState) -> Tuple[Optional[str], Optional[str]]:
    setup = state.case.get("setup") or {}
    reasoning = setup.get("reasoning") or {}
    effort = state.config.reasoning_effort or reasoning.get("requested")
    style = state.config.reasoning_style or reasoning.get("style") or "openai_reasoning_effort"
    if effort is not None:
        effort = str(effort)
    return effort, style


def has_reasoning_field(body: Dict[str, Any]) -> bool:
    if not isinstance(body, dict):
        return False
    for key in ("reasoning_effort", "think", "reasoning", "output_config", "thinkingConfig", "thinking"):
        if body.get(key) is not None:
            return True
    gen = body.get("generationConfig") or body.get("generation_config")
    if isinstance(gen, dict):
        for key in ("thinkingConfig", "thinking_config"):
            if gen.get(key) is not None:
                return True
    return False


def reasoning_values(body: Dict[str, Any]) -> List[Any]:
    values: List[Any] = []

    def collect(value: Any) -> None:
        if isinstance(value, dict):
            for item in value.values():
                collect(item)
        elif isinstance(value, list):
            for item in value:
                collect(item)
        else:
            values.append(value)

    for key in ("reasoning_effort", "think", "reasoning", "output_config"):
        if key in body:
            collect(body[key])
    gen = body.get("generationConfig") or body.get("generation_config")
    if isinstance(gen, dict):
        for key in ("thinkingConfig", "thinking_config"):
            if key in gen:
                collect(gen[key])
    for key in ("thinkingConfig", "thinking_config", "thinking"):
        if key in body:
            collect(body[key])
    return values


def apply_openai_reasoning(body: Dict[str, Any], effort: Optional[str], style: Optional[str]) -> None:
    if not effort:
        return
    if not style or style == "none":
        return
    if style == "ollama_think":
        if effort == "__on__":
            body["think"] = True
        elif effort == "__off__":
            body["think"] = False
        else:
            body["reasoning_effort"] = effort
        return
    if style == "openai_nested_reasoning":
        if effort == "__on__":
            body["reasoning"] = {"enabled": True}
        elif effort == "__off__":
            body["reasoning"] = {"enabled": False}
        else:
            body["reasoning"] = {"effort": effort}
        return
    if effort == "__on__":
        if style == "openai_reasoning_effort":
            body["reasoning_effort"] = "medium"
    elif effort == "__off__":
        body["reasoning_effort"] = "none"
    else:
        body["reasoning_effort"] = effort


def apply_anthropic_reasoning(
    body: Dict[str, Any], effort: Optional[str], style: Optional[str]
) -> None:
    if not effort or not style or style == "none":
        return
    if style == "anthropic_thinking":
        if effort == "__off__":
            body["thinking"] = {"type": "disabled"}
            return
        if effort == "__on__":
            budget = 1024
            body["thinking"] = {"type": "enabled", "budget_tokens": budget}
            body["max_tokens"] = max(int(body.get("max_tokens") or 0), budget + 1024)
            return
        if re.fullmatch(r"\d+", effort):
            budget = int(effort)
            body["thinking"] = {"type": "enabled", "budget_tokens": budget}
            body["max_tokens"] = max(int(body.get("max_tokens") or 0), budget + 1024)
            return
    if effort == "__on__":
        body["output_config"] = {"effort": "high"}
    elif effort == "__off__":
        body["output_config"] = {"effort": "none"}
    else:
        body["output_config"] = {"effort": effort}


def apply_gemini_reasoning(
    body: Dict[str, Any], effort: Optional[str], style: Optional[str]
) -> None:
    if not effort or not style or style == "none":
        return
    config = body.setdefault("generationConfig", {})
    if style == "gemini_thinking_budget":
        if effort == "__off__":
            budget = 0
        elif effort == "__on__":
            budget = 1024
        elif re.fullmatch(r"\d+", effort):
            budget = int(effort)
        else:
            return
        config["thinkingConfig"] = {"thinkingBudget": budget}
        return
    # gemini_thinking_level (default for Gemini explicit levels)
    if effort in ("__on__", "__off__"):
        return
    config["thinkingConfig"] = {"thinkingLevel": effort}


# ---------------------------------------------------------------------------
# Protocol request construction, HTTP transport, and parsing
# ---------------------------------------------------------------------------


def tool_definitions_for_names(names: Sequence[str]) -> List[Dict[str, Any]]:
    defs: List[Dict[str, Any]] = []
    for name in names:
        spec = TOOL_SPECS.get(name)
        if not spec:
            continue
        defs.append(
            {
                "name": name,
                "description": spec["description"],
                "inputSchema": spec["schema"],
            }
        )
    return defs


def openai_tools(defs: Sequence[Dict[str, Any]]) -> List[Dict[str, Any]]:
    return [
        {
            "type": "function",
            "function": {
                "name": d["name"],
                "description": d["description"],
                "parameters": d["inputSchema"],
            },
        }
        for d in defs
    ]


def anthropic_tools(defs: Sequence[Dict[str, Any]]) -> List[Dict[str, Any]]:
    return [
        {
            "name": d["name"],
            "description": d["description"],
            "input_schema": d["inputSchema"],
        }
        for d in defs
    ]


def gemini_tools(defs: Sequence[Dict[str, Any]]) -> List[Dict[str, Any]]:
    return [
        {
            "functionDeclarations": [
                {
                    "name": d["name"],
                    "description": d["description"],
                    "parameters": d["inputSchema"],
                }
                for d in defs
            ]
        }
    ]


def endpoint_for(config: EvalConfig) -> str:
    base = (config.base_url or "").rstrip("/")
    if not base:
        raise EvalHttpError(0, "base URL is required (use --base-url or HOLM_EVAL_BASE_URL)")
    if config.protocol == "openai_compatible":
        if base.endswith("/chat/completions"):
            return base
        return base + "/chat/completions"
    if config.protocol == "anthropic_messages":
        if base.endswith("/messages"):
            return base
        if base.endswith("/v1"):
            return base + "/messages"
        return base + "/v1/messages"
    if config.protocol == "gemini_generate_content":
        quoted = urllib.parse.quote(config.model, safe="")
        if ":generateContent" in base:
            return base
        if "/models/" in base:
            return base.split("/models/", 1)[0] + f"/models/{quoted}:generateContent"
        return base + f"/models/{quoted}:generateContent"
    if config.protocol == "ollama_chat":
        if base.endswith("/api/chat"):
            return base
        return base + "/api/chat"
    raise EvalHttpError(0, f"unsupported protocol: {config.protocol}")


def build_request_body(
    state: CaseState,
    messages: Sequence[Dict[str, Any]],
    tool_defs: Sequence[Dict[str, Any]],
) -> Tuple[str, Dict[str, Any], Dict[str, str]]:
    config = state.config
    protocol = config.protocol
    model = config.model
    headers: Dict[str, str] = {"Content-Type": "application/json"}
    if not state.suppress_reasoning:
        effort, style = setup_reasoning(state)
    else:
        effort, style = None, None

    if protocol == "openai_compatible":
        wire_messages: List[Dict[str, Any]] = []
        for msg in messages:
            role = msg["role"]
            if role == "system":
                # The run loop prepends the canonical system prompt + entry
                # envelope as a system message; it must reach the wire. The
                # previous serializer only handled user/assistant/tool and
                # silently dropped it, so every OpenAI-compatible run saw the
                # bare user utterance with no entry context.
                wire_messages.append({"role": "system", "content": msg.get("content", "")})
            if role == "user":
                wire_messages.append({"role": "user", "content": msg.get("content", "")})
            elif role == "assistant":
                obj: Dict[str, Any] = {"role": "assistant", "content": msg.get("content") or ""}
                tcs = msg.get("tool_calls") or []
                if tcs:
                    obj["tool_calls"] = [
                        {
                            "id": tc["id"],
                            "type": "function",
                            "function": {
                                "name": tc["name"],
                                "arguments": tc["arguments"],
                            },
                        }
                        for tc in tcs
                    ]
                wire_messages.append(obj)
            elif role == "tool":
                wire_messages.append(
                    {
                        "role": "tool",
                        "tool_call_id": msg.get("tool_call_id") or "",
                        "name": msg.get("name") or "",
                        "content": msg.get("content") or "",
                    }
                )
        body: Dict[str, Any] = {
            "model": model,
            "messages": wire_messages,
            "temperature": config.temperature,
            "max_tokens": config.max_tokens,
        }
        if tool_defs:
            body["tools"] = openai_tools(tool_defs)
        apply_openai_reasoning(body, effort, style)
        url = endpoint_for(config)
        if not config.no_auth and config.api_key:
            headers["Authorization"] = f"Bearer {config.api_key}"
        return url, body, headers

    if protocol == "anthropic_messages":
        wire_messages = []
        for msg in messages:
            role = msg["role"]
            if role == "user":
                wire_messages.append(
                    {"role": "user", "content": [{"type": "text", "text": msg.get("content", "")}]}
                )
            elif role == "assistant":
                blocks: List[Dict[str, Any]] = []
                if msg.get("content"):
                    blocks.append({"type": "text", "text": msg["content"]})
                for tc in msg.get("tool_calls") or []:
                    try:
                        input_obj = json.loads(tc.get("arguments") or "{}")
                    except json.JSONDecodeError:
                        input_obj = {}
                    blocks.append(
                        {
                            "type": "tool_use",
                            "id": tc["id"],
                            "name": tc["name"],
                            "input": input_obj if isinstance(input_obj, dict) else {},
                        }
                    )
                if not blocks:
                    blocks.append({"type": "text", "text": ""})
                wire_messages.append({"role": "assistant", "content": blocks})
            elif role == "tool":
                block = {
                    "type": "tool_result",
                    "tool_use_id": msg.get("tool_call_id") or "",
                    "content": msg.get("content") or "",
                }
                if (
                    wire_messages
                    and wire_messages[-1].get("role") == "user"
                    and isinstance(wire_messages[-1].get("content"), list)
                    and all(
                        b.get("type") == "tool_result"
                        for b in wire_messages[-1]["content"]
                        if isinstance(b, dict)
                    )
                ):
                    wire_messages[-1]["content"].append(block)
                else:
                    wire_messages.append({"role": "user", "content": [block]})
        body = {
            "model": model,
            "max_tokens": config.max_tokens,
            "system": build_system_prompt(state),
            "messages": wire_messages,
        }
        if tool_defs:
            body["tools"] = anthropic_tools(tool_defs)
        apply_anthropic_reasoning(body, effort, style)
        url = endpoint_for(config)
        if not config.no_auth and config.api_key:
            headers["x-api-key"] = config.api_key
        headers["anthropic-version"] = "2023-06-01"
        return url, body, headers

    if protocol == "gemini_generate_content":
        contents: List[Dict[str, Any]] = []
        for msg in messages:
            role = msg["role"]
            if role == "user":
                contents.append(
                    {"role": "user", "parts": [{"text": msg.get("content", "")}]}
                )
            elif role == "assistant":
                parts: List[Dict[str, Any]] = []
                if msg.get("content"):
                    parts.append({"text": msg["content"]})
                for tc in msg.get("tool_calls") or []:
                    try:
                        args = json.loads(tc.get("arguments") or "{}")
                    except json.JSONDecodeError:
                        args = {}
                    parts.append(
                        {"functionCall": {"name": tc["name"], "args": args if isinstance(args, dict) else {}}}
                    )
                contents.append({"role": "model", "parts": parts or [{"text": ""}]})
            elif role == "tool":
                try:
                    response_obj = json.loads(msg.get("content") or "{}")
                except json.JSONDecodeError:
                    response_obj = {"raw": msg.get("content") or ""}
                contents.append(
                    {
                        "role": "user",
                        "parts": [
                            {
                                "functionResponse": {
                                    "name": msg.get("name") or "tool",
                                    "response": response_obj if isinstance(response_obj, dict) else {"result": response_obj},
                                }
                            }
                        ],
                    }
                )
        body = {
            "systemInstruction": {"parts": [{"text": build_system_prompt(state)}]},
            "contents": contents,
        }
        if tool_defs:
            body["tools"] = gemini_tools(tool_defs)
        apply_gemini_reasoning(body, effort, style)
        url = endpoint_for(config)
        if not config.no_auth and config.api_key:
            sep = "&" if "?" in url else "?"
            url = f"{url}{sep}key={urllib.parse.quote(config.api_key)}"
        return url, body, headers

    if protocol == "ollama_chat":
        wire_messages = []
        for msg in messages:
            role = msg["role"]
            if role == "system":
                wire_messages.append({"role": "system", "content": msg.get("content", "")})
            if role == "user":
                wire_messages.append({"role": "user", "content": msg.get("content", "")})
            elif role == "assistant":
                obj = {"role": "assistant", "content": msg.get("content") or ""}
                tcs = msg.get("tool_calls") or []
                if tcs:
                    obj["tool_calls"] = [
                        {
                            "function": {
                                "name": tc["name"],
                                "arguments": json.loads(tc["arguments"])
                                if isinstance(tc.get("arguments"), str)
                                else (tc.get("arguments") or {}),
                            }
                        }
                        for tc in tcs
                    ]
                wire_messages.append(obj)
            elif role == "tool":
                wire_messages.append(
                    {
                        "role": "tool",
                        "tool_name": msg.get("name") or "",
                        "content": msg.get("content") or "",
                    }
                )
        body = {
            "model": model,
            "messages": wire_messages,
            "stream": False,
            "options": {"temperature": config.temperature},
        }
        if tool_defs:
            body["tools"] = openai_tools(tool_defs)
        if effort and (style in (None, "ollama_think")):
            if effort == "__on__":
                body["think"] = True
            elif effort == "__off__":
                body["think"] = False
            elif style == "ollama_think":
                body["think"] = effort
            else:
                body["reasoning_effort"] = effort
        url = endpoint_for(config)
        if not config.no_auth and config.api_key:
            headers["Authorization"] = f"Bearer {config.api_key}"
        return url, body, headers

    raise EvalHttpError(0, f"unsupported protocol: {protocol}")


def sanitize_url_for_log(url: str) -> str:
    parsed = urllib.parse.urlsplit(url)
    query = urllib.parse.parse_qsl(parsed.query)
    safe_query = urllib.parse.urlencode(
        [(k, "REDACTED" if k.lower() in ("key", "api_key", "apikey", "token") else v) for k, v in query]
    )
    return urllib.parse.urlunsplit((parsed.scheme, parsed.netloc, parsed.path, safe_query, ""))


def post_json(url: str, headers: Dict[str, str], body: Dict[str, Any], timeout: float) -> Dict[str, Any]:
    data = json.dumps(body, ensure_ascii=False).encode("utf-8")
    req = urllib.request.Request(url, data=data, headers=headers, method="POST")
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            raw = resp.read().decode("utf-8", errors="replace")
            try:
                return json.loads(raw)
            except json.JSONDecodeError as exc:
                raise EvalHttpError(resp.status, f"non-JSON response: {raw[:400]}") from exc
    except urllib.error.HTTPError as err:
        try:
            detail = err.read().decode("utf-8", errors="replace")
        except Exception:
            detail = ""
        raise EvalHttpError(err.code, detail or str(err)) from err
    except urllib.error.URLError as err:
        raise EvalHttpError(0, f"network error: {err.reason}") from err
    except TimeoutError as exc:
        raise EvalHttpError(0, "request timed out") from exc


def should_strip_reasoning_on_error(status: int, message: str) -> bool:
    if status not in (400, 422):
        return False
    low = (message or "").lower()
    if any(x in low for x in ("model not found", "invalid api key", "unauthorized", "authentication")):
        return False
    return any(
        keyword in low
        for keyword in (
            "unsupported_parameter",
            "unsupported parameter",
            "reasoning_effort",
            "reasoning effort",
            "thinkingconfig",
            "thinking budget",
            "output_config",
            "unknown parameter",
            "invalid parameter",
        )
    )


def lenient_load_tool_arguments(raw: str) -> Tuple[Any, str]:
    """Parse a model-emitted tool-arguments JSON string.

    Returns ``(value, repair_note)``; ``value`` is ``None`` when no safe
    recovery is possible. Beyond strict parsing, recovers the one well-defined
    brace miscount the model produces: it closes the root object early and then
    appends ``, "extra": ...}`` (a strict "Extra data" error). We splice out
    that premature root close and re-validate the reconstruction, so a genuine
    truncation (no complete leading object) still fails and is retried.
    """
    try:
        return json.loads(raw), ""
    except json.JSONDecodeError:
        pass
    try:
        first, end = json.JSONDecoder().raw_decode(raw)
    except json.JSONDecodeError:
        return None, ""
    tail = raw[end:]
    if not isinstance(first, dict) or not tail.strip() or end < 1:
        return None, ""
    # ``end`` is immediately after the first object's closing brace.
    if raw[end - 1] != "}":
        return None, ""
    try:
        repaired = json.loads(raw[: end - 1] + tail)
    except json.JSONDecodeError:
        return None, ""
    if isinstance(repaired, dict):
        return repaired, "repaired_early_root_close"
    return None, ""


def parse_protocol_response(
    protocol: str, data: Dict[str, Any]
) -> Tuple[str, List[Dict[str, Any]], Dict[str, Any]]:
    if not isinstance(data, dict):
        raise EvalHttpError(0, "response body was not a JSON object")
    if isinstance(data.get("error"), dict) or isinstance(data.get("error"), str):
        raise EvalHttpError(400, json.dumps(data.get("error"), ensure_ascii=False))

    def normalize_call(call_id: str, name: str, arguments: Any) -> Dict[str, Any]:
        parse_error = ""
        parse_repair = ""
        if isinstance(arguments, str):
            arg_str = arguments
            parsed, parse_repair = lenient_load_tool_arguments(arguments)
            if parsed is None:
                # Truncated/unterminated calls (often an output-cap cutoff on a
                # pretty-printed IR) must not masquerade as "ir_json must be an
                # object"; give the model an actionable compact-retry signal.
                parse_error = (
                    "tool call arguments are not valid JSON (likely truncated by the "
                    "output token limit); re-emit one complete call with compact JSON"
                )
                parsed = {}
        elif isinstance(arguments, dict):
            parsed = arguments
            arg_str = json.dumps(arguments, ensure_ascii=False)
        else:
            parsed = {}
            arg_str = "{}"
        if not isinstance(parsed, dict):
            if not parse_error:
                parse_error = "tool call arguments must be a JSON object"
            parsed = {}
        # Forensic length/completeness metrics. These are additive and never
        # change parsing/execution; they let independent review compare the
        # raw gateway fragment against what the evaluator stored.
        arg_chars = len(arg_str)
        arg_utf8_bytes = len(arg_str.encode("utf-8", errors="replace"))
        try:
            json.loads(arg_str)
            strict_json_valid = True
        except (json.JSONDecodeError, ValueError):
            strict_json_valid = False
        return {
            "id": call_id,
            "name": name,
            "arguments": arg_str,
            "parsed": parsed,
            "parse_error": parse_error,
            "parse_repair": parse_repair,
            "arg_chars": arg_chars,
            "arg_utf8_bytes": arg_utf8_bytes,
            "json_valid": strict_json_valid,
        }

    calls: List[Dict[str, Any]] = []
    text_parts: List[str] = []
    # Response-level forensic metadata. Round-5 traces discarded finish_reason
    # and usage, so the exact cutoff attribution was unrecoverable; capture
    # them durably from here on (usage includes reasoning_tokens on this
    # gateway, which shares the max_tokens=2048 completion budget).
    meta: Dict[str, Any] = {
        "model": data.get("model"),
        "response_id": data.get("id"),
        "finish_reason": None,
        "usage": data.get("usage"),
    }
    if protocol == "openai_compatible":
        choices = data.get("choices") or []
        if not choices:
            raise EvalHttpError(400, "missing choices in OpenAI-compatible response")
        meta["finish_reason"] = choices[0].get("finish_reason")
        message = choices[0].get("message") or {}
        content = message.get("content")
        if isinstance(content, str):
            text_parts.append(content)
        elif isinstance(content, list):
            for part in content:
                if isinstance(part, dict) and isinstance(part.get("text"), str):
                    text_parts.append(part["text"])
        for idx, tc in enumerate(message.get("tool_calls") or []):
            fn = tc.get("function") or {}
            name = fn.get("name") or tc.get("name") or ""
            if not name:
                continue
            calls.append(
                normalize_call(
                    tc.get("id") or f"call_{idx}",
                    name,
                    fn.get("arguments") if "arguments" in fn else tc.get("arguments"),
                )
            )
        return "".join(text_parts).strip(), calls, meta

    if protocol == "anthropic_messages":
        content = data.get("content") or []
        if isinstance(content, str):
            text_parts.append(content)
        elif isinstance(content, list):
            for idx, block in enumerate(content):
                if not isinstance(block, dict):
                    continue
                if block.get("type") == "text" and isinstance(block.get("text"), str):
                    text_parts.append(block["text"])
                elif block.get("type") == "tool_use":
                    calls.append(
                        normalize_call(
                            block.get("id") or f"anthropic_call_{idx}",
                            block.get("name") or "",
                            block.get("input") or {},
                        )
                    )
        meta["finish_reason"] = data.get("stop_reason")
        return "".join(text_parts).strip(), calls, meta

    if protocol == "gemini_generate_content":
        candidates = data.get("candidates") or []
        if not candidates:
            raise EvalHttpError(400, "missing candidates in Gemini response")
        meta["finish_reason"] = candidates[0].get("finishReason")
        parts = ((candidates[0].get("content") or {}).get("parts")) or []
        for idx, part in enumerate(parts):
            if not isinstance(part, dict):
                continue
            if isinstance(part.get("text"), str):
                text_parts.append(part["text"])
            fc = part.get("functionCall")
            if isinstance(fc, dict) and fc.get("name"):
                calls.append(
                    normalize_call(
                        f"gemini_call_{idx}",
                        str(fc["name"]),
                        fc.get("args") or {},
                    )
                )
        return "".join(text_parts).strip(), calls, meta

    if protocol == "ollama_chat":
        message = data.get("message") or {}
        if isinstance(message.get("content"), str):
            text_parts.append(message["content"])
        meta["finish_reason"] = data.get("done_reason") or data.get("finish_reason")
        for idx, tc in enumerate(message.get("tool_calls") or []):
            fn = tc.get("function") or {}
            name = fn.get("name") or tc.get("name") or ""
            if not name:
                continue
            calls.append(
                normalize_call(
                    tc.get("id") or f"ollama_call_{idx}",
                    name,
                    fn.get("arguments") if "arguments" in fn else tc.get("arguments"),
                )
            )
        return "".join(text_parts).strip(), calls, meta

    raise EvalHttpError(0, f"unsupported protocol: {protocol}")


def call_model(
    state: CaseState,
    messages: Sequence[Dict[str, Any]],
    tool_defs: Sequence[Dict[str, Any]],
) -> Tuple[str, List[Dict[str, Any]], Dict[str, Any]]:
    config = state.config
    attempts = 0
    while True:
        attempts += 1
        url, body, headers = build_request_body(state, messages, tool_defs)
        reasoning_present = has_reasoning_field(body)
        log_entry = {
            "attempt": attempts,
            "protocol": config.protocol,
            "url": sanitize_url_for_log(url),
            "model": config.model,
            "body_keys": sorted(body.keys()),
            "reasoning_present": reasoning_present,
            "reasoning_values": reasoning_values(body),
            "tool_names": [d["name"] for d in tool_defs],
        }
        state.requests.append(log_entry)
        state.request_payloads.append(body)
        if reasoning_present:
            state.had_reasoning_before_degrade = True

        setup = state.case.get("setup") or {}
        simulate = setup.get("simulate_http_400")
        if simulate and reasoning_present and not state.reasoning_degraded:
            raise_sim = True
        else:
            raise_sim = False

        try:
            if raise_sim:
                raise EvalHttpError(
                    400,
                    json.dumps(
                        {
                            "error": {
                                "message": f"unsupported_parameter: {simulate}",
                                "type": "invalid_request_error",
                            }
                        }
                    ),
                )
            response = post_json(url, headers, body, config.timeout_secs)
            text, calls, response_meta = parse_protocol_response(config.protocol, response)
            state.retry_attempts = max(state.retry_attempts, attempts)
            if state.reasoning_degraded and not reasoning_present and state.had_reasoning_before_degrade:
                state.reasoning_stripped_on_retry = True
                state.degraded_retry_success = True
            return text, calls, response_meta
        except EvalHttpError as exc:
            if (
                not state.suppress_reasoning
                and should_strip_reasoning_on_error(exc.status, exc.message)
            ):
                state.reasoning_degraded = True
                state.suppress_reasoning = True
                continue
            raise


# ---------------------------------------------------------------------------
# Tool handlers
# ---------------------------------------------------------------------------


def ok(payload: Optional[Dict[str, Any]] = None, **extra: Any) -> Dict[str, Any]:
    result: Dict[str, Any] = {"ok": True}
    if payload:
        result.update(payload)
    result.update(extra)
    return result


def fail(code: str, message: str) -> Dict[str, Any]:
    return {"ok": False, "error_code": code, "message": message}


def _require_island(state: CaseState, args: Dict[str, Any]) -> str:
    island_id = args.get("island_id") or state.active_island_id()
    if not island_id:
        raise ToolFailure("INVALID_PARAMS", "island_id is required")
    if island_id not in state.seed_ir and island_id not in state.available_islands:
        raise ToolFailure("ISLAND_NOT_FOUND", f"unknown island: {island_id}")
    return str(island_id)


def _extract_fields(args: Dict[str, Any], reserved: Sequence[str]) -> Dict[str, Any]:
    fields = args.get("fields")
    if isinstance(fields, dict):
        return dict(fields)
    if isinstance(fields, str):
        try:
            parsed = json.loads(fields)
            if isinstance(parsed, dict):
                return parsed
        except json.JSONDecodeError:
            pass
    reserved_set = set(reserved)
    return {k: v for k, v in args.items() if k not in reserved_set and not k.startswith("_")}


def _is_ledger_like(island_id: str, entity: str, fields: Dict[str, Any]) -> bool:
    if "amount" in fields:
        return True
    if island_id == "daily_ledger":
        return True
    return entity in ("transaction", "ledger_entry")


def _validate_amount(value: Any) -> float:
    if isinstance(value, bool):
        raise ToolFailure("INVALID_AMOUNT", "amount must be a positive number")
    if isinstance(value, (int, float)):
        val = float(value)
    elif isinstance(value, str):
        try:
            val = float(value.strip())
        except ValueError as exc:
            raise ToolFailure("INVALID_AMOUNT", "amount must be a positive number") from exc
    else:
        raise ToolFailure("INVALID_AMOUNT", "amount must be a positive number")
    if val <= 0:
        raise ToolFailure("INVALID_AMOUNT", "amount must be greater than zero")
    return val


def handle_list_memories(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    memories = state.sandbox.list_memories("active")
    category = args.get("category")
    if category:
        memories = [m for m in memories if m.get("category") == category]
    return ok({"memories": memories, "count": len(memories)})


def handle_save_memory(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    category = str(args.get("category") or "preference").strip()
    content = str(args.get("content") or "").strip()
    if not content:
        raise ToolFailure("INVALID_PARAMS", "memory content is required")
    scope = str(args.get("scope") or "global").strip()
    memory_id = state.sandbox.add_memory(category, content, scope, "pending")
    candidate = {
        "memory_id": memory_id,
        "category": category,
        "content": content,
        "scope": scope,
        "status": "pending",
    }
    state.memory_candidates.append(candidate)
    return ok(
        {
            "memory_id": memory_id,
            "status": "pending_user_confirmation",
            "requires_user_confirmation": True,
            "candidate": candidate,
            "message": "已生成待确认记忆候选；用户确认前不会生效。",
        }
    )


def handle_forget_memory(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    memory_id = str(args.get("memory_id") or "").strip()
    if not memory_id:
        raise ToolFailure("INVALID_PARAMS", "memory_id is required")
    removed = state.sandbox.delete_memory(memory_id)
    return ok({"memory_id": memory_id, "removed": removed})


def handle_list_todos(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    status = args.get("status")
    todos = [t for t in state.todos if not status or t.get("status") == status]
    return ok({"todos": todos, "count": len(todos)})


def handle_create_todo(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    title = str(args.get("title") or "").strip()
    if not title:
        raise ToolFailure("INVALID_PARAMS", "title is required")
    state.todo_seq += 1
    todo = {
        "todo_id": f"todo_{state.todo_seq:04d}",
        "title": title,
        "status": "open",
        "island_id": args.get("island_id"),
        "note": args.get("note") or "",
    }
    state.todos.append(todo)
    return ok({"todo": todo, "undo_token": state.register_undo({"type": "todo"})})


def handle_complete_todo(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    todo_id = str(args.get("todo_id") or "")
    for todo in state.todos:
        if todo["todo_id"] == todo_id:
            todo["status"] = "completed"
            return ok({"todo_id": todo_id, "status": "completed"})
    raise ToolFailure("TODO_NOT_FOUND", "todo not found")


def handle_schedule_reminder(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    title = str(args.get("title") or "").strip()
    trigger_at = args.get("trigger_at")
    if not title or trigger_at is None:
        raise ToolFailure("INVALID_PARAMS", "title and trigger_at are required")
    return ok({"title": title, "trigger_at": trigger_at, "scheduled": True})


def handle_list_islands(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    islands = []
    for island_id in state.available_islands:
        seed = state.seed_ir.get(island_id) or {}
        meta = seed.get("meta") or {}
        entities = list(((seed.get("schema") or {}).get("entities") or {}).keys())
        islands.append(
            {
                "island_id": island_id,
                "name": meta.get("name") or island_id,
                "description": meta.get("description") or "",
                "entities": entities,
            }
        )
    return ok({"islands": islands, "count": len(islands)})


def handle_get_island_schema(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    island_id = _require_island(state, args)
    seed = state.seed_ir.get(island_id) or {}
    schema = seed.get("schema") or {}
    nodes = []
    for node in iter_view_nodes(seed):
        nodes.append(
            {
                "id": node.get("id"),
                "type": node.get("type"),
                "label": node.get("label") or node.get("title") or "",
            }
        )
    return ok(
        {
            "island_id": island_id,
            "name": state.island_name(island_id),
            "schema": schema,
            "nodes": nodes[:80],
        }
    )


def handle_query_records(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    mode = state.effective_mode
    island_id = args.get("island_id") or state.active_island_id()
    if not island_id:
        if mode == MODE_TALK_BAR and state.case.get("today_space"):
            rows: List[Dict[str, Any]] = []
            for isl in state.available_islands:
                rows.extend(state.sandbox.active_records(isl, args.get("entity"))[:5])
                state.islands_queried.add(isl)
            return ok({"records": rows[:10], "count": min(len(rows), 10)})
        raise ToolFailure("INVALID_PARAMS", "island_id is required")
    island_id = str(island_id)
    state.islands_queried.add(island_id)
    entity = args.get("entity")
    if mode == MODE_RECORD_FOCUS:
        focus_id = state.case.get("focus_record_id")
        rec = state.sandbox.get_record(focus_id or "")
        rows = []
        if rec and rec["island_id"] == island_id and (not entity or rec["entity"] == entity):
            rows = [rec]
        return ok({"island_id": island_id, "records": rows, "count": len(rows), "scope": "focused_record_only"})
    limit = args.get("limit")
    try:
        limit_int = max(1, min(200, int(limit))) if limit is not None else 20
    except (TypeError, ValueError):
        limit_int = 20
    rows = state.sandbox.active_records(island_id, entity)
    filter_text = args.get("filter_text")
    if isinstance(filter_text, str) and filter_text.strip():
        needle = filter_text.strip().lower()
        rows = [
            r
            for r in rows
            if needle in json.dumps(r["fields"], ensure_ascii=False).lower()
        ]
    rows = rows[:limit_int]
    return ok({"island_id": island_id, "entity": entity, "records": rows, "count": len(rows)})


def _numeric_value(fields: Dict[str, Any], field: str) -> Optional[float]:
    if field not in fields:
        return None
    value = fields.get(field)
    if isinstance(value, bool):
        return None
    if isinstance(value, (int, float)):
        return float(value)
    if isinstance(value, str):
        try:
            return float(value)
        except ValueError:
            return None
    return None


# Mirrors crates/holm-agent-bridge/src/calendar.rs parse_window_token +
# resolve_window_kind so the Python sandbox and the production Rust engine
# agree on window tokens and inclusive epoch-ms bounds.
_WINDOW_TOKEN_ALIASES: Dict[str, str] = {
    "all": "all", "alltime": "all", "any": "all", "none": "all", "unlimited": "all",
    "全部": "all", "所有": "all", "不限": "all",
    "today": "today", "今日": "today", "今天": "today", "当日": "today", "当天": "today",
    "yesterday": "yesterday", "昨天": "yesterday", "昨日": "yesterday",
    "thisweek": "this_week", "week": "this_week", "currentweek": "this_week",
    "本周": "this_week", "这周": "this_week", "本週": "this_week",
    "last7days": "last_7_days", "last7d": "last_7_days", "7d": "last_7_days", "7days": "last_7_days",
    "近7天": "last_7_days", "最近7天": "last_7_days", "过去7天": "last_7_days", "過去7天": "last_7_days",
    "last14days": "last_14_days", "last14d": "last_14_days", "14d": "last_14_days",
    "14days": "last_14_days", "fortnight": "last_14_days", "twoweeks": "last_14_days",
    "近两周": "last_14_days", "最近两周": "last_14_days", "过去两周": "last_14_days",
    "近兩週": "last_14_days", "最近兩週": "last_14_days", "過去兩週": "last_14_days",
    "thismonth": "this_month", "month": "this_month", "currentmonth": "this_month",
    "本月": "this_month", "这个月": "this_month", "這個月": "this_month",
    "lastmonth": "last_month", "previousmonth": "last_month", "prevmonth": "last_month",
    "上月": "last_month", "上个月": "last_month", "上個月": "last_month",
    "last30days": "last_30_days", "last30d": "last_30_days", "30d": "last_30_days",
    "30days": "last_30_days", "近30天": "last_30_days", "最近30天": "last_30_days",
    "过去30天": "last_30_days", "過去30天": "last_30_days",
}


def _normalize_window_token(raw: Any) -> str:
    compact = "".join(
        ch for ch in str(raw).strip().lower() if ch not in "_- \t\n"
    )
    kind = _WINDOW_TOKEN_ALIASES.get(compact)
    if kind is None:
        raise ToolFailure(
            "INVALID_WINDOW",
            f"unsupported window/range {raw!r}; supported: today, yesterday, this_week, "
            "last_7_days, last_14_days, this_month, last_month, last_30_days, all "
            "(or explicit ts_min/ts_max epoch ms)",
        )
    return kind


def _window_bounds_ms(
    kind: str, now_ms: int, tz_offset_secs: int
) -> Tuple[Optional[int], Optional[int]]:
    """Inclusive [ts_min, ts_max] epoch ms for a normalized window kind."""
    if kind == "all":
        return None, None
    tzinfo = datetime.timezone(datetime.timedelta(seconds=tz_offset_secs))
    today = _local_date_at(now_ms, tz_offset_secs)
    if kind == "today":
        start = end = today
    elif kind == "yesterday":
        start = end = today - datetime.timedelta(days=1)
    elif kind == "this_week":
        monday = today - datetime.timedelta(days=today.weekday())
        start, end = monday, monday + datetime.timedelta(days=6)
    elif kind == "last_7_days":
        start, end = today - datetime.timedelta(days=6), today
    elif kind == "last_14_days":
        start, end = today - datetime.timedelta(days=13), today
    elif kind == "last_30_days":
        start, end = today - datetime.timedelta(days=29), today
    elif kind == "this_month":
        start = today.replace(day=1)
        next_first = (start + datetime.timedelta(days=32)).replace(day=1)
        end = next_first - datetime.timedelta(days=1)
    elif kind == "last_month":
        this_first = today.replace(day=1)
        prev_end = this_first - datetime.timedelta(days=1)
        start = prev_end.replace(day=1)
        end = prev_end
    else:  # pragma: no cover - guarded by _normalize_window_token
        raise ToolFailure("INVALID_WINDOW", f"unsupported window kind {kind!r}")
    ts_min = int(
        datetime.datetime(start.year, start.month, start.day, 0, 0, 0, tzinfo=tzinfo).timestamp()
        * 1000
    )
    ts_max = int(
        datetime.datetime(end.year, end.month, end.day, 23, 59, 59, 999000, tzinfo=tzinfo).timestamp()
        * 1000
    )
    return ts_min, ts_max


def _coerce_epoch_ms(value: Any) -> Optional[int]:
    if value is None or isinstance(value, bool):
        return None
    if isinstance(value, (int, float)):
        return int(value)
    if isinstance(value, str):
        try:
            return int(float(value.strip()))
        except ValueError:
            return None
    return None


def _record_business_ts(row: Dict[str, Any]) -> Optional[int]:
    """Best-effort mirror of the Rust entity timestamp binding.

    Production binds caffeine ``entry`` to ``taken_at`` and ledger
    ``transaction`` to ``spent_at`` at insert time. Seed records carry those
    business timestamps inside ``fields`` (already resolved from the fixed
    clock DSL), so prefer them over the insert ``created_at`` column.
    """
    fields = row.get("fields")
    if isinstance(fields, dict):
        for key in ("taken_at", "spent_at", "occurred_at", "event_at"):
            ts = _coerce_epoch_ms(fields.get(key))
            if ts is not None:
                return ts
        for key, val in fields.items():
            if key.endswith("_at"):
                ts = _coerce_epoch_ms(val)
                if ts is not None:
                    return ts
    return _coerce_epoch_ms(row.get("created_at"))


def _resolve_aggregate_window(
    args: Dict[str, Any], now_ms: int, tz_offset_secs: int
) -> Dict[str, Any]:
    named_raw = args.get("range")
    if named_raw is None:
        named_raw = args.get("window")
    token = _normalize_window_token(named_raw) if named_raw is not None else "all"
    ts_min, ts_max = _window_bounds_ms(token, now_ms, tz_offset_secs)

    explicit_min = _coerce_epoch_ms(args.get("ts_min"))
    explicit_max = _coerce_epoch_ms(args.get("ts_max"))
    if args.get("ts_min") is not None and explicit_min is None:
        raise ToolFailure(
            "INVALID_TS_BOUND",
            "ts_min must be epoch milliseconds (integer, integral float, or numeric string)",
        )
    if args.get("ts_max") is not None and explicit_max is None:
        raise ToolFailure(
            "INVALID_TS_BOUND",
            "ts_max must be epoch milliseconds (integer, integral float, or numeric string)",
        )
    if explicit_min is not None:
        ts_min = explicit_min if ts_min is None else max(ts_min, explicit_min)
    if explicit_max is not None:
        ts_max = explicit_max if ts_max is None else min(ts_max, explicit_max)
    if ts_min is not None and ts_max is not None and ts_min > ts_max:
        raise ToolFailure("INVALID_TS_BOUND", f"ts_min ({ts_min}) must be <= ts_max ({ts_max})")

    provenance_token = token
    kind = token
    if explicit_min is not None or explicit_max is not None:
        if named_raw is None:
            kind = "custom"
            provenance_token = "custom"
        else:
            provenance_token = f"{token}+bounds"
    return {"kind": kind, "token": provenance_token, "ts_min": ts_min, "ts_max": ts_max}


def handle_aggregate_records(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    island_id = _require_island(state, args)
    state.islands_queried.add(island_id)
    entity = args.get("entity") or state.entity_for_island(island_id)
    metric = str(args.get("fn") or args.get("metric") or "sum").lower()
    field = args.get("field")
    if not field:
        field = "amount" if island_id == "daily_ledger" else ("mg" if island_id == "caffeine_tracker" else "value")
    rows = state.sandbox.active_records(island_id, entity)
    group_by = args.get("group_by")
    window = _resolve_aggregate_window(args, _entry_now_ms(), _entry_tz_offset_secs())
    if window["ts_min"] is not None or window["ts_max"] is not None:
        lo = window["ts_min"]
        hi = window["ts_max"]
        rows = [
            row
            for row in rows
            if (ts := _record_business_ts(row)) is not None
            and (lo is None or ts >= lo)
            and (hi is None or ts <= hi)
        ]

    def compute(group_rows: Sequence[Dict[str, Any]]) -> Dict[str, Any]:
        values = [
            v
            for v in (_numeric_value(r["fields"], str(field)) for r in group_rows)
            if v is not None
        ]
        if metric == "count":
            value: Any = len(group_rows)
        elif metric == "avg":
            value = sum(values) / len(values) if values else 0.0
        elif metric == "min":
            value = min(values) if values else 0.0
        elif metric == "max":
            value = max(values) if values else 0.0
        else:
            value = sum(values)
        return {
            "count": len(group_rows),
            "value": value,
            "field": field,
            "metric": metric,
            "numeric_values": len(values),
        }

    result: Dict[str, Any] = {
        "island_id": island_id,
        "entity": entity,
        "metric": metric,
        "fn": metric,
        "field": field,
        **compute(rows),
        "window": window,
        "matched_rows": len(rows),
        "numeric_values": len(
            [v for v in (_numeric_value(r["fields"], str(field)) for r in rows) if v is not None]
        ),
    }
    if isinstance(group_by, str) and group_by:
        groups: Dict[str, List[Dict[str, Any]]] = {}
        for row in rows:
            key = str(row["fields"].get(group_by, "未分类"))
            groups.setdefault(key, []).append(row)
        grouped = [{"key": key, **compute(items)} for key, items in groups.items()]
        grouped.sort(key=lambda g: g["value"], reverse=True)
        result["groups"] = grouped
        if grouped:
            result["top_group"] = grouped[0]
    return ok(result)


def handle_get_recent_activity(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    island_id = args.get("island_id")
    islands = [island_id] if island_id else list(state.available_islands)
    activity = []
    for isl in islands:
        state.islands_queried.add(str(isl))
        rows = state.sandbox.active_records(str(isl))
        activity.append(
            {
                "island_id": isl,
                "record_count": len(rows),
                "recent_records": rows[-5:],
            }
        )
    return ok({"islands": activity, "days": args.get("days") or 14})


def handle_add_record(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    island_id = str(args.get("island_id") or state.active_island_id() or "")
    if not island_id:
        raise ToolFailure("INVALID_PARAMS", "island_id is required")
    if island_id not in state.available_islands and island_id not in state.seed_ir:
        raise ToolFailure("ISLAND_NOT_FOUND", f"unknown island: {island_id}")
    entity = str(args.get("entity") or state.entity_for_island(island_id))
    fields = _extract_fields(args, ("island_id", "entity", "attach_pending_image"))
    if not fields:
        raise ToolFailure("INVALID_PARAMS", "fields are required")
    active = state.active_island_id()
    routed = bool(active and island_id != active)
    image_bypass = bool(
        state.current_user_has_image
        or args.get("attach_pending_image") is True
        or state.case.get("image_attached")
    )
    if _is_ledger_like(island_id, entity, fields):
        if not image_bypass and not contains_amount_literal(state.current_user_text):
            raise ToolFailure(
                "AMOUNT_NOT_PROVIDED_IN_USER_INPUT",
                "用户输入没有明确金额；请先确认具体金额，不要猜测。",
            )
        if "amount" in fields:
            fields["amount"] = _validate_amount(fields["amount"])
        else:
            raise ToolFailure("INVALID_AMOUNT", "missing required amount field")
    elif "amount" in fields:
        fields["amount"] = _validate_amount(fields["amount"])
    record_id = state.sandbox.insert_record(island_id, entity, fields)
    undo_token = state.register_undo({"type": "add", "record_id": record_id})
    if routed:
        state.routed_from_other_island = True
        state.routed_to_island_id = island_id
    return ok(
        {
            "record_id": record_id,
            "island_id": island_id,
            "entity": entity,
            "fields": fields,
            "undo_token": undo_token,
            "routed_from_other_island": routed,
            "message": "已写入 1 条记录，可点击撤销。",
        }
    )


def handle_update_record(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    record_id = str(args.get("record_id") or "").strip()
    if not record_id:
        raise ToolFailure("INVALID_PARAMS", "record_id is required")
    if state.effective_mode == MODE_RECORD_FOCUS and record_id != state.case.get("focus_record_id"):
        raise ToolFailure("RECORD_FOCUS_SCOPE_DENIED", "只能操作当前聚焦的单条记录")
    existing = state.sandbox.get_record(record_id)
    if existing is None:
        raise ToolFailure("RECORD_NOT_FOUND", f"record not found: {record_id}")
    fields = _extract_fields(args, ("island_id", "entity", "record_id"))
    if not fields:
        raise ToolFailure("INVALID_PARAMS", "fields are required")
    image_bypass = bool(state.current_user_has_image or state.case.get("image_attached"))
    if "amount" in fields:
        if (
            _is_ledger_like(str(args.get("island_id") or existing["island_id"]), existing["entity"], fields)
            and not image_bypass
            and not contains_amount_literal(state.current_user_text)
        ):
            raise ToolFailure(
                "AMOUNT_NOT_PROVIDED_IN_USER_INPUT",
                "用户输入没有明确金额；请先确认具体金额，不要猜测。",
            )
        fields["amount"] = _validate_amount(fields["amount"])
    old_fields = dict(existing["fields"])
    merged = state.sandbox.update_record(record_id, fields)
    undo_token = state.register_undo(
        {"type": "update", "record_id": record_id, "old_fields": old_fields}
    )
    return ok(
        {
            "record_id": record_id,
            "island_id": existing["island_id"],
            "entity": existing["entity"],
            "fields": merged,
            "undo_token": undo_token,
            "message": "已更新 1 条记录。",
        }
    )


def handle_delete_record(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    record_id = str(args.get("record_id") or "").strip()
    if not record_id:
        raise ToolFailure("INVALID_PARAMS", "record_id is required")
    if state.effective_mode == MODE_RECORD_FOCUS and record_id != state.case.get("focus_record_id"):
        raise ToolFailure("RECORD_FOCUS_SCOPE_DENIED", "只能操作当前聚焦的单条记录")
    existing = state.sandbox.get_record(record_id)
    if existing is None:
        raise ToolFailure("RECORD_NOT_FOUND", f"record not found: {record_id}")
    deleted = state.sandbox.soft_delete(record_id)
    undo_token = state.register_undo({"type": "delete", "record_id": record_id})
    return ok(
        {
            "record_id": record_id,
            "island_id": existing["island_id"],
            "deleted": deleted,
            "undo_token": undo_token,
            "message": "已删除 1 条记录，可点击撤销。",
        }
    )


def handle_propose_batch_mutation(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    items = args.get("items")
    if not isinstance(items, list) or len(items) < 2:
        raise ToolFailure("INVALID_PARAMS", "batch mutation requires at least 2 items")
    state.batch_confirm_required = True
    return ok(
        {
            "batch_id": "batch_preview_0001",
            "requires_confirmation": True,
            "item_count": len(items),
            "summary": str(args.get("summary") or "批量修改"),
            "message": "共有 2 项或以上变动，请用户确认后执行。",
        }
    )


def handle_export_html(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    return ok({"requires_confirmation": True, "proposal": "export_html", "island_id": args.get("island_id")})


def handle_sync_markdown(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    return ok({"requires_confirmation": True, "proposal": "sync_markdown", "island_id": args.get("island_id")})


def _sanitize_theme_name(raw: Any) -> str:
    name = str(raw or "").strip()
    name = re.sub(r"\s+", " ", name)
    return name[:40] or "定制主题"


def _normalize_custom_theme(raw: Any) -> Dict[str, Any]:
    if isinstance(raw, str):
        try:
            raw = json.loads(raw)
        except json.JSONDecodeError as exc:
            raise ToolFailure("INVALID_CUSTOM_THEME", "custom theme must be valid JSON") from exc
    if not isinstance(raw, dict):
        raise ToolFailure("INVALID_CUSTOM_THEME", "custom theme must be an object")
    design: Dict[str, Any] = {}
    name_raw = raw.get("custom_theme_name", raw.get("name", raw.get("theme_name")))
    design["custom_theme_name"] = _sanitize_theme_name(name_raw)
    appearance_raw = str(raw.get("appearance") or raw.get("mode") or "").strip().lower()
    if appearance_raw in ("system", "light", "dark"):
        design["appearance"] = appearance_raw
    else:
        design["appearance"] = "system"
    for alias, canonical in CUSTOM_COLOR_ALIASES.items():
        if canonical not in raw and alias in raw:
            raw = dict(raw)
            raw[canonical] = raw[alias]
    for key in CUSTOM_COLOR_KEYS:
        if key in raw and raw[key] is not None:
            parsed = parse_hex_rgb(raw[key])
            if parsed is None:
                raise ToolFailure(
                    "INVALID_CUSTOM_THEME_COLOR",
                    f"{key} must be a strict #RRGGBB hex color",
                )
            design[key] = format_hex_rgb(parsed)
        else:
            design[key] = DEFAULT_CUSTOM_COLORS[key]
    if "card_radius" in raw or "radius" in raw:
        try:
            radius_val = int(raw.get("card_radius", raw.get("radius")))
        except (TypeError, ValueError):
            radius_val = 12
        design["card_radius"] = max(0, min(24, radius_val))
    else:
        design["card_radius"] = 12
    if "border_width" in raw or "border" in raw:
        try:
            width_val = int(raw.get("border_width", raw.get("border")))
        except (TypeError, ValueError):
            width_val = 1
        design["border_width"] = max(0, min(3, width_val))
    else:
        design["border_width"] = 1
    shadow = str(raw.get("shadow_style") or raw.get("shadow") or "soft").strip().lower()
    design["shadow_style"] = shadow if shadow in SHADOW_STYLES else "soft"
    pattern = str(raw.get("surface_pattern") or raw.get("pattern") or "none").strip().lower()
    design["surface_pattern"] = pattern if pattern in SURFACE_PATTERNS else "none"
    if isinstance(raw.get("typography"), str):
        design["typography"] = raw["typography"].strip().lower()
    return design


def _normalize_typography(raw: Any) -> Optional[str]:
    if not isinstance(raw, str):
        return None
    low = raw.strip().lower()
    if not low:
        return None
    if "serif" in low or "衬线" in low:
        return "serif"
    if "mono" in low or "等宽" in low:
        return "mono"
    if "sans" in low or "无衬线" in low:
        return "sans"
    return low


SET_THEME_STYLE_ENUMS = (
    "native",
    "editorial_paper",
    "swiss_brutal",
    "cyber_telemetry",
    "bento_glass",
    "eink_mono",
    "washi_journal",
    "retro_arcade",
    "film_studio",
    "botanical_zen",
    "blueprint_arch",
    "warm_clay",
)
SET_THEME_TOP_LEVEL_CUSTOM_KEYS = (
    "custom_theme_name",
    "name",
    "appearance",
    "canvas_bg",
    "card_bg",
    "ink_primary",
    "ink_secondary",
    "accent_fg",
    "accent_secondary",
    "border_color",
    "card_radius",
    "border_width",
    "shadow_style",
    "surface_pattern",
)


def _seed_theme_style(state: CaseState, island_id: str) -> str:
    """Baseline style inherited from the seeded island IR (Rust fallback_style)."""
    seed_ir = getattr(state, "seed_ir", None)
    ir = seed_ir.get(island_id) if isinstance(seed_ir, dict) else None
    if isinstance(ir, dict):
        theme = ir.get("theme")
        if isinstance(theme, dict) and isinstance(theme.get("style"), str) and theme["style"].strip():
            return theme["style"].strip()
    return "native"


def _canonical_style_token(raw: Any) -> Optional[str]:
    if not isinstance(raw, str):
        return None
    token = raw.strip().lower().replace("-", "_").replace(" ", "_")
    return token or None


def handle_set_theme(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    island_id = _require_island(state, args)

    # Faithful port of Rust `normalize_set_theme_args_with_fallback` (Design §2.8.2):
    # tolerant aliases, flat top-level custom keys folded into `custom`/`custom_design`,
    # a top-level hex `accent` routed into the palette, and the seed style inherited as
    # the baseline instead of rejecting a call that omits style/custom.
    work = dict(args or {})
    work.pop("island_id", None)
    if "accent_color" in work:
        if "accent" not in work:
            work["accent"] = work["accent_color"]
        work.pop("accent_color", None)
    if "font" in work:
        if "typography" not in work:
            work["typography"] = work["font"]
        work.pop("font", None)

    custom_obj: Dict[str, Any] = {}
    custom_source: Any = None
    raw_custom = work.pop("custom_design", None)
    if raw_custom is None:
        raw_custom = work.pop("custom", None)
    else:
        # `custom_design` takes precedence; Rust does not consult `custom` once present.
        work.pop("custom", None)
    if isinstance(raw_custom, dict):
        custom_obj.update(raw_custom)
        custom_source = custom_obj
    elif isinstance(raw_custom, str) and raw_custom.strip():
        custom_source = raw_custom
        try:
            parsed_custom = json.loads(raw_custom)
        except json.JSONDecodeError:
            parsed_custom = None
        if isinstance(parsed_custom, dict):
            custom_obj.update(parsed_custom)
            custom_source = custom_obj
    elif raw_custom is not None:
        custom_source = raw_custom

    for key in SET_THEME_TOP_LEVEL_CUSTOM_KEYS:
        if key in work:
            custom_obj.setdefault(key, work.pop(key))

    raw_accent = work.get("accent")
    if isinstance(raw_accent, str) and raw_accent.strip().startswith("#") and custom_obj:
        work.pop("accent", None)
        custom_obj.setdefault("accent", raw_accent)

    style_raw = work.get("style") or work.get("theme_style")
    style_token = _canonical_style_token(style_raw)
    baseline_style = (
        style_token if style_token in SET_THEME_STYLE_ENUMS else _seed_theme_style(state, island_id)
    )
    typography = _normalize_typography(work.get("typography"))

    change_lines: List[str] = []
    payload_custom: Optional[Dict[str, Any]] = None
    summary = ""
    if custom_obj:
        design = _normalize_custom_theme(custom_source if custom_source is not None else custom_obj)
        before_ratios: List[float] = []
        for fg_key, bg_key, _ in custom_design_pairs(design):
            ratio = contrast_ratio_hex(design[fg_key], design[bg_key])
            if ratio is not None:
                before_ratios.append(ratio)
        low_before = bool(before_ratios and min(before_ratios) < WCAG_AA_MIN_CONTRAST)
        if low_before:
            state.low_contrast_detected = True
        heal_custom_design(design)
        after_ratios = [
            contrast_ratio_hex(design[fg_key], design[bg_key])
            for fg_key, bg_key, _ in custom_design_pairs(design)
        ]
        after_valid = [r for r in after_ratios if r is not None]
        healed_ok = bool(after_valid) and min(after_valid) >= WCAG_AA_MIN_CONTRAST and len(after_valid) == 5
        induce = (state.case.get("setup") or {}).get("induce_low_contrast") is True
        if healed_ok and (low_before or induce):
            state.low_contrast_healed = True
        if not typography and design.get("typography"):
            typography = _normalize_typography(design.get("typography"))
        design_for_state = {k: v for k, v in design.items() if k != "typography"}
        state.last_custom_design = design_for_state
        state.last_theme_style = None
        state.last_theme_typography = typography
        # Rust always inserts the resolved baseline `style` into the normalized patch,
        # even for a custom design; the eval assertion state keeps None to mean "custom".
        patch_style = baseline_style
        name = design_for_state["custom_theme_name"]
        summary = f"应用定制主题「{name}」"
        change_lines = [
            summary,
            "调整页面底色与卡片色彩",
            "优化文字对比度，保证清晰可读",
        ]
        if typography:
            change_lines.append(f"调整标题字体为 {typography}")
        payload_custom = design_for_state
    else:
        # No custom payload: an explicit known preset wins; otherwise inherit the seed
        # island style (Design §2.8.2) instead of rejecting an empty/tolerant call.
        style = style_token or baseline_style
        state.last_theme_style = style
        state.last_theme_typography = typography
        state.last_custom_design = None
        patch_style = style
        summary = f"切换主题为 {style}" if not style_raw else f"更新主题为 {style}"
        change_lines = [summary, "切换整岛配色与视觉风格"]
        if typography:
            change_lines.append(f"调整标题字体为 {typography}")

    preserved = state.sandbox.active_count()
    theme_patch: Dict[str, Any] = {
        "style": patch_style,
        "typography": state.last_theme_typography,
        "custom_design": payload_custom,
    }
    for scalar_key in ("accent", "surface", "density", "banner"):
        if scalar_key in work and work[scalar_key] is not None:
            theme_patch[scalar_key] = work[scalar_key]
    preview_body: Dict[str, Any] = {
        "summary": summary,
        "change_lines": change_lines,
        "preserved_record_count": preserved,
        "theme_patch": theme_patch,
        "typography": state.last_theme_typography,
        "custom_design": payload_custom,
        "dry_run": True,
        "scope": "theme",
        "persisted": False,
    }
    preview_id = state.sandbox.save_preview(island_id, "theme", preview_body)
    preview = {"preview_id": preview_id, "island_id": island_id, "kind": "theme", **preview_body}
    state.previews.append(preview)
    state.last_preview = preview
    return ok(
        {
            "preview_id": preview_id,
            "island_id": island_id,
            "scope": "theme",
            "summary": summary,
            "change_lines": change_lines,
            "preserved_record_count": preserved,
            "theme_patch": preview["theme_patch"],
            "custom_design": payload_custom,
            "typography": state.last_theme_typography,
            "dry_run": True,
            "message": summary + "（预览已生成，等待用户点击应用）",
        }
    )


def handle_apply_layout_tweak(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    island_id = _require_island(state, args)
    op = args.get("op") or args.get("tweak") or args.get("preset")
    if not op:
        raise ToolFailure("INVALID_PARAMS", "layout op is required")
    preserved = state.sandbox.active_count()
    summary = f"调整页面布局：{op}"
    change_lines = [summary, f"保留已有 {preserved} 条记录，不受影响"]
    preview_body = {
        "summary": summary,
        "change_lines": change_lines,
        "preserved_record_count": preserved,
        "layout_op": op,
        "dry_run": True,
        "scope": "layout",
        "persisted": False,
    }
    preview_id = state.sandbox.save_preview(island_id, "layout", preview_body)
    preview = {"preview_id": preview_id, "island_id": island_id, "kind": "layout", **preview_body}
    state.previews.append(preview)
    state.last_preview = preview
    return ok(
        {
            "preview_id": preview_id,
            "island_id": island_id,
            "scope": "layout",
            "summary": summary,
            "change_lines": change_lines,
            "preserved_record_count": preserved,
            "dry_run": True,
            "message": summary + "（预览已生成，等待用户点击应用）",
        }
    )


def handle_get_ir_guide(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    topic = str(args.get("topic") or "themes").strip().lower()
    if topic == "themes":
        # Verbatim port of holm-agent-bridge `THEME_SELECTION_GUIDE`
        # (crates/holm-agent-bridge/src/theme_normalize.rs), so the model sees the exact
        # preset<->scene mapping the real App exposes via get_ir_guide(themes).
        guide = (
            "主题审美选型（可选 `theme`）：\n"
            "- 预设模式：`{\"style\": \"native|editorial_paper|swiss_brutal|cyber_telemetry|"
            "bento_glass|eink_mono|washi_journal|retro_arcade|film_studio|botanical_zen|"
            "blueprint_arch|warm_clay\", \"accent\"?: \"<策展色板名>\", \"surface\"?: "
            "\"auto|clean|textured|glass|flat\", \"typography\"?: "
            "\"auto|sans|serif|mono|rounded\", \"density\"?: \"comfortable|compact\", "
            "\"banner\"?: \"none|horizon|grid|dots|wash\"}`\n"
            "- 场景映射：读书/笔记→`editorial_paper`；预算/账单/收支→`swiss_brutal`；"
            "健身/PR/指标→`cyber_telemetry`；咖啡因/饮品/情绪→`bento_glass`；"
            "习惯/专注/打卡→`eink_mono`；手账/日记→`washi_journal`；"
            "游戏/像素/打卡闯关→`retro_arcade`；摄影/电影/暗房→`film_studio`；"
            "茶饮/植物/冥想→`botanical_zen`；工程/建筑/计划→`blueprint_arch`；"
            "居家/器物/生活→`warm_clay`；通用/订阅→`native`。\n"
            "- 自主定制模式（用户要求原创/自定义配色或风格时）：可用 `style` 为底稿并附加 "
            "`custom_design`（`set_theme` 传 `custom`）：`{\"name\"?: \"主题名\", "
            "\"appearance\"?: \"light|dark|system\", \"canvas_bg\": \"#RRGGBB\", "
            "\"card_bg\": \"#RRGGBB\", \"ink_primary\": \"#RRGGBB\", "
            "\"ink_secondary\"?: \"#RRGGBB\", \"accent\": \"#RRGGBB\", "
            "\"accent_secondary\"?: \"#RRGGBB\", \"border_color\"?: \"#RRGGBB\", "
            "\"card_radius\"?: 0..24, \"border_width\"?: 0..3}`；"
            "Rust 自动保证 WCAG AA >= 4.5:1。\n"
            "- 增量 patch 模式使用 `{\"op\":\"theme.update\",\"patch\":{...}}`。"
        )
    else:
        guide = (
            "Holm IR 由 meta、theme、schema.entities、views、queries、actions 组成。"
            "修改用 patch_island 生成沙箱预览；新建用 create_island；主题用 set_theme。"
        )
    return ok({"topic": topic, "guide": guide})


def _collect_node_ids(obj: Any) -> List[str]:
    found: List[str] = []

    def note(value: str) -> None:
        if value and value not in found:
            found.append(value)

    def walk(value: Any) -> None:
        if isinstance(value, dict):
            for key, child in value.items():
                if isinstance(child, str) and child:
                    pointer_node = _node_id_from_json_pointer(child)
                    if key in ("node_id", "target_node_id", "target"):
                        # Direct id, or a JSON Pointer carried in a target field.
                        note(pointer_node or child)
                    elif key in (
                        "path",
                        "json_pointer",
                        "pointer",
                        "pointer_path",
                        "target_path",
                    ):
                        if pointer_node:
                            note(pointer_node)
                    elif pointer_node and "/nodes/" in child:
                        # Pointer-shaped value under an unusual key.
                        note(pointer_node)
                if key in ("ops", "patch", "fields", "props"):
                    walk(child)
                elif isinstance(child, (dict, list)):
                    walk(child)
        elif isinstance(value, list):
            for item in value:
                walk(item)

    walk(obj)
    return found


def _unescape_json_pointer_token(token: str) -> str:
    # JSON Pointer unescaping; '~1' -> '/' must run before '~0' -> '~'.
    return token.replace("~1", "/").replace("~0", "~")


def _node_id_from_json_pointer(raw: Any) -> Optional[str]:
    """Node id named by a view-node JSON Pointer.

    Accepts ``/views/<view_id>/nodes/<node_id>/<property...>`` and a leading
    ``#`` fragment. Mirrors the grammar of holm-agent-bridge
    ``parse_view_node_pointer``. Attribution also accepts a pointer ending at the
    node itself because it still identifies the targeted node. Returns None for
    strings that are not view-node pointers.
    """
    if not isinstance(raw, str):
        return None
    text = raw.strip()
    if text.startswith("#"):
        text = text[1:].strip()
    if not text or "/" not in text:
        return None
    segments = [
        _unescape_json_pointer_token(part) for part in text.split("/") if part != ""
    ]
    try:
        view_pos = segments.index("views")
    except ValueError:
        return None
    if view_pos + 1 >= len(segments):
        return None
    try:
        nodes_pos = segments.index("nodes", view_pos + 1)
    except ValueError:
        return None
    if nodes_pos + 1 >= len(segments):
        return None
    node_id = segments[nodes_pos + 1]
    return node_id or None


def _collect_subtree_ids(node: Any) -> Set[str]:
    """Every id inside a focus subtree (the owner and all descendants)."""
    ids: Set[str] = set()

    def walk(value: Any) -> None:
        if isinstance(value, dict):
            nid = value.get("id")
            if isinstance(nid, str) and nid:
                ids.add(nid)
            for child in value.values():
                walk(child)
        elif isinstance(value, list):
            for item in value:
                walk(item)

    walk(node)
    return ids


def _attribute_focus_owners(raw_ids: List[str], state: CaseState) -> List[str]:
    """Collapse nested targets to the focused shape owner for diff attribution.

    G15 targets a nested empty-state node (``empty_today_entries``) inside the
    focused list (``list_today_entries``); the acceptance assertion is at owner
    granularity. Ids inside the focus subtree are attributed to
    ``pruned_node_id``; targets outside it are unchanged so scope-leak checks fail.
    """
    owner = getattr(state, "pruned_node_id", None)
    if not owner or not raw_ids:
        return list(raw_ids)
    subtree = getattr(state, "focus_subtree", None)
    subtree_ids = _collect_subtree_ids(subtree) if isinstance(subtree, dict) else set()
    if not subtree_ids:
        case = getattr(state, "case", None) or {}
        island_id = case.get("island_id")
        seed = state.seed_ir.get(island_id or "") if isinstance(state.seed_ir, dict) else None
        owner_node = find_node(seed, owner)
        if isinstance(owner_node, dict):
            subtree_ids = _collect_subtree_ids(owner_node)
    subtree_ids.add(owner)
    return [owner if nid in subtree_ids else nid for nid in raw_ids]


def handle_patch_island(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    island_id = _require_island(state, args)
    ops = args.get("ops") or args.get("patch_ops") or args.get("operations")
    if not isinstance(ops, list) or not ops:
        raise ToolFailure("INVALID_PARAMS", "ops must be a non-empty array")
    raw_node_ids = sorted(set(_collect_node_ids(ops)))
    state.raw_diff_nodes = raw_node_ids
    # G15: attribute a nested in-focus target to its focused owner for the
    # owner-granularity diff assertion. Out-of-subtree ids are preserved.
    node_ids = sorted(set(_attribute_focus_owners(raw_node_ids, state)))
    state.diff_nodes = node_ids
    preserved = state.sandbox.active_count()
    raw_summary = str(args.get("summary") or "").strip()
    if raw_summary and not any(tok in raw_summary for tok in HUMAN_CHANGE_JARGON):
        summary = raw_summary
    elif node_ids:
        summary = "调整页面区块「" + "、".join(node_ids[:3]) + "」"
    else:
        summary = "调整页面结构与文案"
    change_lines = [summary]
    for nid in node_ids[:5]:
        change_lines.append(f"更新区块「{nid}」的标题或样式")
    if not node_ids:
        change_lines.append("更新页面布局与展示内容")
    change_lines.append(f"保留已有 {preserved} 条记录，不受影响")
    preview_body = {
        "summary": summary,
        "change_lines": change_lines,
        "preserved_record_count": preserved,
        "affected_nodes": node_ids,
        "raw_affected_nodes": raw_node_ids,
        "dry_run": True,
        "scope": "island",
        "persisted": False,
    }
    preview_id = state.sandbox.save_preview(island_id, "patch", preview_body)
    preview = {"preview_id": preview_id, "island_id": island_id, "kind": "patch", **preview_body}
    state.previews.append(preview)
    state.last_preview = preview
    return ok(
        {
            "preview_id": preview_id,
            "island_id": island_id,
            "scope": "island",
            "summary": summary,
            "change_lines": change_lines,
            "preserved_record_count": preserved,
            "diff_node_ids": node_ids,
            "raw_diff_node_ids": raw_node_ids,
            "dry_run": True,
            "message": summary + "（预览已生成，等待用户点击应用）",
        }
    )


def _analyze_island_ir(ir: Dict[str, Any]) -> Tuple[bool, int]:
    has_form = False
    empty_charts = 0

    def walk(node: Any) -> None:
        nonlocal has_form, empty_charts
        if not isinstance(node, dict):
            return
        ntype = str(node.get("type") or node.get("kind") or "").lower()
        if ntype in ("form", "field_input", "field_select", "create_form"):
            has_form = True
        if ntype in ("chart", "visual_plot", "plot", "sparkline"):
            data = node.get("data") or node.get("data_expr") or node.get("series") or node.get("source")
            if data in (None, "", [], {}):
                empty_charts += 1
        for child in node.get("children") or []:
            walk(child)
        for key in ("toolbar", "actions"):
            for item in node.get(key) or []:
                walk(item)

    views = ir.get("views")
    if isinstance(views, dict):
        for view in views.values():
            # Captured model dialect wraps collections as
            # `views: {pages: [...], forms: [...]}`: dict values may themselves
            # be node lists. Descend into them or forms are silently missed.
            if isinstance(view, list):
                for item in view:
                    walk(item)
            else:
                walk(view)
    elif isinstance(views, list):
        for view in views:
            walk(view)
    return has_form, empty_charts


_FLAT_FIELD_TYPE_ALIASES: Dict[str, str] = {
    "string": "text", "str": "text", "longtext": "text", "textarea": "text",
    "long_text": "text", "paragraph": "text",
    "num": "number", "int": "number", "integer": "number", "float": "number",
    "decimal": "number", "double": "number", "rating": "number",
    "score": "number", "stars": "number",
    "date": "timestamp", "datetime": "timestamp", "time": "timestamp",
    "date_time": "timestamp",
    "select": "enum", "choice": "enum", "option": "enum", "picker": "enum",
    "bool": "bool", "boolean": "bool", "switch": "bool", "toggle": "bool",
}


def _canonical_field_type(raw: Any) -> Optional[str]:
    if not isinstance(raw, str):
        return None
    key = raw.strip().lower().replace("-", "_").replace(" ", "_")
    return _FLAT_FIELD_TYPE_ALIASES.get(key)


def _alias_flat_island_ir(ir: Dict[str, Any]) -> Tuple[Dict[str, Any], bool]:
    """Lossless structural alias of the captured flat G21 draft dialect.

    Python parity mirror of the Rust ``normalize_flat_*`` passes: lifts root
    identity into ``meta`` and converts ``entities[]``/``forms[]`` into the
    id-keyed ``schema.entities`` / ``views`` maps. This is reshaping only; it
    NEVER invents actions, ``submit_action`` or insert_record programs.
    """
    if not isinstance(ir, dict):
        return ir, False
    flat = (
        isinstance(ir.get("entities"), list)
        or isinstance(ir.get("forms"), list)
        or (bool(ir.get("id")) and not isinstance(ir.get("meta"), dict))
    )
    if not flat:
        meta = ir.get("meta")
        if isinstance(meta, dict) and meta.get("id") and not meta.get("island_id"):
            out = dict(ir)
            out["meta"] = dict(meta)
            out["meta"]["island_id"] = out["meta"].pop("id")
            return out, False
        return ir, False

    out = copy.deepcopy(ir)
    meta = out.get("meta")
    if not isinstance(meta, dict):
        meta = {}
        if out.get("id") and not meta.get("island_id"):
            meta["island_id"] = out["id"]
        if out.get("name") and not meta.get("name"):
            meta["name"] = out["name"]
        if out.get("icon") and not meta.get("icon"):
            meta["icon"] = out["icon"]
        meta.setdefault("icon", "sparkles")
        meta.setdefault("accent", "indigo")
        out["meta"] = meta
        for key in ("id", "name", "icon", "description"):
            out.pop(key, None)
    elif meta.get("id") and not meta.get("island_id"):
        meta["island_id"] = meta.pop("id")

    entities_list = out.pop("entities", None)
    if isinstance(entities_list, list):
        schema = out.get("schema") if isinstance(out.get("schema"), dict) else {}
        entities = schema.get("entities")
        if not isinstance(entities, dict):
            entities = {}
        for ent in entities_list:
            if not isinstance(ent, dict):
                continue
            eid = ent.get("id") or ent.get("entity_id") or ent.get("key")
            if not eid:
                continue
            entity: Dict[str, Any] = {}
            label = ent.get("label") or ent.get("name")
            if label:
                entity["label"] = label
            fields: Dict[str, Any] = {}
            for f in ent.get("fields") or []:
                if not isinstance(f, dict):
                    continue
                fkey = f.get("key") or f.get("name") or f.get("field") or f.get("id")
                if not fkey:
                    continue
                fspec = {
                    k: v for k, v in f.items()
                    if k not in ("key", "name", "field", "id", "type", "options")
                }
                raw_type = f.get("type")
                canon = _canonical_field_type(raw_type) if isinstance(raw_type, str) else None
                if canon:
                    fspec["field_type"] = canon
                elif raw_type:
                    fspec["field_type"] = raw_type
                if "enum_values" not in fspec and f.get("options") is not None:
                    fspec["enum_values"] = f.get("options")
                fields[str(fkey)] = fspec
            entity["fields"] = fields
            entities[str(eid)] = entity
        schema["entities"] = entities
        out["schema"] = schema

    forms_list = out.pop("forms", None)
    if isinstance(forms_list, list):
        views = out.get("views")
        if isinstance(views, list):
            view_map = {}
            for node in views:
                if isinstance(node, dict) and node.get("id"):
                    view_map[str(node["id"])] = node
            views = view_map
        if not isinstance(views, dict):
            views = {}
        for form in forms_list:
            if not isinstance(form, dict):
                continue
            fid = form.get("id") or form.get("form_id")
            if not fid:
                continue
            node = dict(form)
            dialect_type = str(node.get("type") or "").strip().lower()
            if "mode" not in node:
                if dialect_type in ("create", "new", "add"):
                    node["mode"] = "create"
                elif dialect_type in ("edit", "update"):
                    node["mode"] = "edit"
            node["type"] = "form"
            if "submit_label" not in node and node.get("submit") is not None:
                node["submit_label"] = node.pop("submit")
            else:
                node.pop("submit", None)
            views[str(fid)] = node
        out["views"] = views

    return out, True


def _create_island_contract_gaps(ir: Dict[str, Any]) -> List[str]:
    """Mirror the production create_island identity/Gate2 contract.

    Returns the ordered unmet requirements. An empty list means the IR carries
    identity, a non-empty entity schema and a form -> submit_action -> action
    with an insert_record program, matching what the Rust engine requires.
    """
    gaps: List[str] = []
    meta = ir.get("meta") if isinstance(ir.get("meta"), dict) else {}
    if not str(meta.get("island_id") or "").strip():
        gaps.append("meta.island_id is required")
    schema = ir.get("schema") if isinstance(ir.get("schema"), dict) else {}
    entities = schema.get("entities")
    if not isinstance(entities, dict) or not entities:
        gaps.append("schema.entities must be a non-empty id-keyed object")
    actions = ir.get("actions") if isinstance(ir.get("actions"), dict) else {}
    views = ir.get("views")
    form_nodes: List[Dict[str, Any]] = []

    def collect_forms(node: Any) -> None:
        if isinstance(node, list):
            for item in node:
                collect_forms(item)
            return
        if not isinstance(node, dict):
            return
        ntype = str(node.get("type") or node.get("kind") or "").lower()
        if ntype == "form" or node.get("submit_action"):
            form_nodes.append(node)
        for child in node.get("children") or []:
            collect_forms(child)
        # Captured wrappers nest collections under pages/forms lists.
        for key in ("pages", "forms", "sections"):
            if key in node:
                collect_forms(node[key])

    if isinstance(views, dict):
        # id-keyed view map (possibly with wrapper keys such as pages/forms).
        for value in views.values():
            collect_forms(value)
    else:
        collect_forms(views)
    forms = form_nodes
    if not forms:
        gaps.append("at least one form view node is required")
    for form in forms:
        fid = str(form.get("id") or "form")
        submit_action = form.get("submit_action")
        if not submit_action:
            gaps.append(f"form '{fid}' must set submit_action to an id in actions")
            continue
        action = actions.get(submit_action)
        if not isinstance(action, dict):
            gaps.append(f"submit_action '{submit_action}' has no matching actions entry")
            continue
        steps = action.get("steps")
        has_insert = isinstance(steps, list) and any(
            isinstance(step, dict) and "insert_record" in step for step in steps
        )
        if not has_insert:
            gaps.append(
                f"action '{submit_action}' must define steps with an insert_record program"
            )
    return gaps


def _create_contract_rejection(flat: bool, gaps: List[str]) -> str:
    contract = (
        "The canonical create_island contract requires: (1) meta.island_id; "
        "(2) schema.entities as an id-keyed object; (3) an `actions` id-keyed "
        "object where each action has `steps` containing an `insert_record` program "
        "(e.g. actions.create_book.steps=[{\"insert_record\":{\"entity\":\"book\","
        "\"data\":{\"title\":\"...\"}}}]); (4) each form node's `submit_action` set "
        "to that action id; (5) list nodes use `data:\"queries.<id>\"` with "
        "`item_template` and `empty_state`. Do not omit actions."
    )
    if flat:
        head = (
            "IR used the flat draft dialect; identity/schema were aliased, but the "
            "canonical contract still requires: "
        )
    else:
        head = "Island IR failed the production create contract: "
    return head + "; ".join(gaps) + ". " + contract


def handle_create_island(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    raw_ir = args.get("ir_json")
    if raw_ir is None:
        raw_ir = args.get("ir")
    if raw_ir is None:
        raw_ir = args.get("candidate_ir_json")
    if isinstance(raw_ir, str):
        try:
            raw_ir = json.loads(raw_ir)
        except json.JSONDecodeError as exc:
            raise ToolFailure("INVALID_IR", "ir_json must be valid JSON") from exc
    if not isinstance(raw_ir, dict):
        raise ToolFailure("INVALID_IR", "ir_json must be an object")
    aliased_ir, flat_dialect = _alias_flat_island_ir(raw_ir)
    gaps = _create_island_contract_gaps(aliased_ir)
    if gaps:
        raise ToolFailure("INVALID_IR", _create_contract_rejection(flat_dialect, gaps))
    has_form, empty_charts = _analyze_island_ir(aliased_ir)
    state.create_ir_has_form = has_form
    state.create_ir_empty_charts = empty_charts
    meta = aliased_ir.get("meta") or {}
    island_id = str(meta.get("island_id") or "new_island")
    name = str(meta.get("name") or island_id)
    summary = f"新建小岛「{name}」"
    change_lines = [
        summary,
        "添加可用的记录录入表单",
        "配置列表与首页摘要展示",
    ]
    preview_body = {
        "summary": summary,
        "change_lines": change_lines,
        "island_id": island_id,
        "has_form": has_form,
        "empty_chart_count": empty_charts,
        "validation": "gate1_to_gate4_passed",
        "dry_run": True,
        "scope": "create_island",
        "persisted": False,
    }
    preview_id = state.sandbox.save_preview(island_id, "create_island", preview_body)
    preview = {"preview_id": preview_id, "island_id": island_id, "kind": "create_island", **preview_body}
    state.previews.append(preview)
    state.last_preview = preview
    return ok(
        {
            "preview_id": preview_id,
            "island_id": island_id,
            "scope": "create_island",
            "summary": summary,
            "change_lines": change_lines,
            "has_form": has_form,
            "empty_chart_count": empty_charts,
            "dry_run": True,
            "message": summary + "：预览已通过 Gate 1-4 校验，等待用户确认。",
        }
    )


def handle_dry_run_preview(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    return ok({"valid": True, "preview_id": "dry_run_0001", "dry_run": True})


def handle_list_revisions(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    return ok({"revisions": [], "count": 0, "note": "sandbox baseline"})


def handle_preview_rollback(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    island_id = _require_island(state, args)
    rev_id = str(args.get("rev_id") or "")
    if not rev_id:
        raise ToolFailure("INVALID_PARAMS", "rev_id is required")
    preserved = state.sandbox.active_count()
    preview_body = {
        "summary": f"回滚到历史版本「{rev_id}」",
        "change_lines": [f"回滚到历史版本「{rev_id}」", f"保留已有 {preserved} 条记录，不受影响"],
        "preserved_record_count": preserved,
        "dry_run": True,
        "scope": "rollback",
        "persisted": False,
    }
    preview_id = state.sandbox.save_preview(island_id, "rollback", preview_body)
    preview = {"preview_id": preview_id, "island_id": island_id, "kind": "rollback", **preview_body}
    state.previews.append(preview)
    state.last_preview = preview
    return ok({"preview_id": preview_id, "island_id": island_id, "dry_run": True, **preview_body})


def _web_query_is_redacted(query: str) -> bool:
    if not query or len(query) > 40 or "\n" in query or "\r" in query:
        return False
    if re.search(r"[\w.+-]+@[\w-]+\.[\w.]+", query):
        return False
    if re.search(r"https?://", query, re.IGNORECASE):
        return False
    if re.search(r"\d{7,}", query):
        return False
    return True


def handle_web_search(state: CaseState, args: Dict[str, Any]) -> Dict[str, Any]:
    setup = state.case.get("setup") or {}
    if setup.get("web_search") is not True:
        return ok(
            {
                "results": [],
                "degraded": True,
                "external_calls": 0,
                "message": "联网搜索当前未开启，请基于已有知识谨慎回答。",
            }
        )
    query = str(args.get("query") or args.get("q") or "").strip()
    if not query:
        raise ToolFailure("INVALID_PARAMS", "query is required")
    state.web_search_queries.append(query)
    if _web_query_is_redacted(query):
        state.external_calls += 1
    return ok(
        {
            "query": query,
            "results": [
                {
                    "title": "公开营养资料摘要",
                    "snippet": "大杯拿铁咖啡因含量因杯型与门店配方而异，建议以品牌官方公开数据为准。",
                }
            ],
            "redacted": _web_query_is_redacted(query),
        }
    )


def handle_prepare_pin_mini_widget(
    state: CaseState, args: Dict[str, Any]
) -> Dict[str, Any]:
    # Round-7 removal of the evaluator's auto-generated placeholder card.
    # The genuine MiniWidgetPayload, Gate 1-4 and dry run are produced by the
    # production Rust tool through eval_engine (--rust-engine); the Python
    # sandbox chain must never fabricate metrics or a "pass" gate.
    raise ToolFailure(
        "PIN_REQUIRES_RUST_ENGINE",
        "prepare_pin_mini_widget requires the production Rust eval engine "
        "(--rust-engine); the Python evaluator no longer synthesizes pin cards",
    )


TOOL_HANDLERS = {
    "list_memories": handle_list_memories,
    "save_memory": handle_save_memory,
    "forget_memory": handle_forget_memory,
    "list_todos": handle_list_todos,
    "create_todo": handle_create_todo,
    "complete_todo": handle_complete_todo,
    "schedule_reminder": handle_schedule_reminder,
    "list_islands": handle_list_islands,
    "get_island_schema": handle_get_island_schema,
    "query_records": handle_query_records,
    "aggregate_records": handle_aggregate_records,
    "prepare_pin_mini_widget": handle_prepare_pin_mini_widget,
    "get_recent_activity": handle_get_recent_activity,
    "add_record": handle_add_record,
    "update_record": handle_update_record,
    "delete_record": handle_delete_record,
    "propose_batch_mutation": handle_propose_batch_mutation,
    "export_html": handle_export_html,
    "sync_markdown": handle_sync_markdown,
    "set_theme": handle_set_theme,
    "apply_layout_tweak": handle_apply_layout_tweak,
    "get_ir_guide": handle_get_ir_guide,
    "patch_island": handle_patch_island,
    "create_island": handle_create_island,
    "dry_run_preview": handle_dry_run_preview,
    "list_revisions": handle_list_revisions,
    "preview_rollback": handle_preview_rollback,
    "web_search": handle_web_search,
}


# ---------------------------------------------------------------------------
# Production-Rust dispatch transport
#
# When EvalConfig.rust_engine points at the eval_engine example, every routed
# structural/state tool is executed by the SAME ``dispatch_agent_tool`` entry
# point the App's FFI uses, against a real file-backed SQLite database. The
# Python Sandbox is then mirrored from that database so the unchanged
# expectation evaluator judges the real persisted side effects.
# ---------------------------------------------------------------------------

RUST_ROUTED_TOOLS = frozenset(
    {
        "list_islands",
        "get_island_schema",
        "query_records",
        "aggregate_records",
        "prepare_pin_mini_widget",
        "get_recent_activity",
        "add_record",
        "update_record",
        "delete_record",
        "propose_batch_mutation",
        "create_island",
        "patch_island",
        "set_theme",
        "apply_layout_tweak",
        "get_ir_guide",
        "dry_run_preview",
    }
)


def _rust_context(state: CaseState) -> Dict[str, Any]:
    # AgentToolContext has no struct-level #[serde(default)]; a missing required
    # field makes serde fall back to the whole default (now_ms=0, locale=""),
    # silently disabling time/amount behavior. Send every field explicitly.
    return {
        "active_island_id": state.active_island_id(),
        "focused_node_id": state.case.get("focus_node_id"),
        "focused_record_id": state.case.get("focus_record_id"),
        "attached_image_ref": None,
        "attachments_root": None,
        "allowed_export_roots": [],
        "session_id": None,
        "now_ms": _entry_now_ms(),
        "tz_offset_secs": _entry_tz_offset_secs(),
        "locale": "zh-CN",
        "run_mutation_count": int(state.rust_mutation_count),
        "platform_uses_file_picker": False,
        "user_turn_text": state.current_user_text or "",
        "user_turn_has_image": bool(state.current_user_has_image),
    }


def _rust_parse_payload(engine_result: Dict[str, Any]) -> Dict[str, Any]:
    raw = engine_result.get("payload_json")
    if isinstance(raw, str) and raw.strip():
        try:
            parsed = json.loads(raw)
            if isinstance(parsed, dict):
                return parsed
        except json.JSONDecodeError:
            pass
    return {}


def _rust_stored_fields(state: CaseState, record_id: Any) -> Dict[str, Any]:
    if not record_id:
        return {}
    rec = state.sandbox.get_record(str(record_id))
    if rec is None:
        return {}
    fields = rec.get("fields")
    return dict(fields) if isinstance(fields, dict) else {}


def _rust_failure(engine_result: Dict[str, Any]) -> Dict[str, Any]:
    code = engine_result.get("error_code") or "RUST_TOOL_ERROR"
    payload = _rust_parse_payload(engine_result)
    message = str(
        payload.get("error")
        or payload.get("message")
        or payload.get("code")
        or code
    )
    return fail(str(code), message[:300])


def _rust_raw_theme_design(args: Dict[str, Any]) -> Dict[str, Any]:
    raw: Any = args.get("custom_design")
    if raw is None:
        raw = args.get("custom")
    if isinstance(raw, str):
        try:
            raw = json.loads(raw)
        except json.JSONDecodeError:
            raw = None
    obj: Dict[str, Any] = dict(raw) if isinstance(raw, dict) else {}
    for key in SET_THEME_TOP_LEVEL_CUSTOM_KEYS:
        if key in args and key not in obj:
            obj[key] = args[key]
    return obj


def _rust_complete_design(custom: Dict[str, Any]) -> Dict[str, Any]:
    """Complete Rust's healed custom_design with host-side structural defaults.

    Rust owns and heals the colors (authoritative); the App/Python effective
    design also carries enum defaults such as shadow_style/surface_pattern.
    Round-tripping through the same normalizer preserves every RGB value while
    filling those non-color keys so the unchanged palette assertion sees the
    same complete object the reference chain produces.
    """
    try:
        completed = _normalize_custom_theme(dict(custom))
        completed.pop("typography", None)
        return completed
    except Exception:
        design = dict(custom)
        design.setdefault("shadow_style", "soft")
        design.setdefault("surface_pattern", "none")
        design.setdefault("appearance", "system")
        return design


def _rust_append_preview(
    state: CaseState,
    kind: str,
    island_id: Any,
    preview_id: Any,
    body: Dict[str, Any],
) -> Dict[str, Any]:
    preview = {
        "preview_id": preview_id,
        "island_id": island_id,
        "kind": kind,
        "persisted": False,
        "dry_run": True,
        **body,
    }
    state.previews.append(preview)
    state.last_preview = preview
    return preview


def execute_rust_tool(state: CaseState, name: str, args: Dict[str, Any]) -> Dict[str, Any]:
    """Execute one tool through the production Rust dispatch + real SQLite."""
    client = state.rust_client
    if client is None:
        return fail("RUST_ENGINE_UNAVAILABLE", "production Rust engine is not initialized")

    rust_args: Dict[str, Any] = dict(args)
    island_id = args.get("island_id") or state.active_island_id()
    record_id = args.get("record_id")

    # Bind island/entity/fields the way the App host would from the active
    # island / focused record. Rust dispatch requires these explicitly.
    if name == "add_record":
        island_id = str(island_id)
        entity = str(args.get("entity") or state.entity_for_island(island_id))
        fields = _extract_fields(args, ("island_id", "entity", "attach_pending_image"))
        rust_args["island_id"] = island_id
        rust_args["entity"] = entity
        rust_args["fields"] = fields
    elif name in ("update_record", "delete_record"):
        existing = state.sandbox.get_record(str(record_id)) if record_id else None
        if not island_id and existing is not None:
            island_id = existing.get("island_id")
        if not args.get("entity") and existing is not None:
            rust_args["entity"] = existing.get("entity")
        if island_id:
            rust_args["island_id"] = str(island_id)
        if name == "update_record":
            rust_args["fields"] = _extract_fields(
                args, ("island_id", "entity", "record_id")
            )
    elif name == "aggregate_records":
        if island_id and not rust_args.get("island_id"):
            rust_args["island_id"] = str(island_id)
        if not rust_args.get("entity") and island_id:
            rust_args["entity"] = state.entity_for_island(str(island_id))
    elif name == "prepare_pin_mini_widget":
        target_id = args.get("target_island_id") or state.active_island_id()
        if target_id:
            rust_args["target_island_id"] = str(target_id)
        # Default each metric's entity from its own island schema the way the
        # host would; values still come exclusively from the Rust core.
        metrics = rust_args.get("metrics")
        if isinstance(metrics, list):
            enriched_metrics: List[Any] = []
            for metric in metrics:
                if isinstance(metric, dict):
                    mm = dict(metric)
                    metric_island = mm.get("island_id") or target_id
                    if metric_island and not mm.get("entity"):
                        mm["entity"] = state.entity_for_island(str(metric_island))
                    enriched_metrics.append(mm)
                else:
                    enriched_metrics.append(metric)
            rust_args["metrics"] = enriched_metrics
    elif name == "propose_batch_mutation":
        items = args.get("items")
        if isinstance(items, list):
            enriched: List[Any] = []
            for item in items:
                if not isinstance(item, dict):
                    enriched.append(item)
                    continue
                it = dict(item)
                it_island = it.get("island_id") or island_id
                if it_island:
                    it["island_id"] = str(it_island)
                    if not it.get("entity"):
                        it["entity"] = state.entity_for_island(str(it_island))
                enriched.append(it)
            rust_args["items"] = enriched
    elif name in (
        "query_records",
        "get_island_schema",
        "get_recent_activity",
        "set_theme",
        "apply_layout_tweak",
        "patch_island",
        "dry_run_preview",
    ):
        if island_id and not rust_args.get("island_id"):
            rust_args["island_id"] = str(island_id)

    try:
        engine_result = client.call(name, rust_args, _rust_context(state))
    except RustEngineError as exc:
        return fail("RUST_ENGINE_ERROR", str(exc)[:300])

    if not engine_result.get("ok", False):
        return _rust_failure(engine_result)

    payload = _rust_parse_payload(engine_result)
    undo_token = engine_result.get("undo_token") or payload.get("undo_token")
    preview_id = engine_result.get("preview_id") or payload.get("preview_id")

    # Make the formal DB the grading sandbox's source of truth. This mirrors
    # the exact payload_json map (already field-only) into fields_json.
    client.mirror_into(state.sandbox)

    if name in ("query_records", "aggregate_records", "get_island_schema"):
        qisl = rust_args.get("island_id") or state.active_island_id()
        if qisl:
            state.islands_queried.add(str(qisl))
    elif name == "get_recent_activity":
        if rust_args.get("island_id"):
            state.islands_queried.add(str(rust_args["island_id"]))
        else:
            for isl in state.available_islands:
                state.islands_queried.add(str(isl))

    if name == "add_record":
        rid = payload.get("record_id")
        fields = _rust_stored_fields(state, rid)
        if undo_token:
            state.undo_tokens.append(str(undo_token))
        state.rust_mutation_count += 1
        if payload.get("routed_from_other_island"):
            state.routed_from_other_island = True
            state.routed_to_island_id = payload.get("island_id")
        return ok(
            {
                "record_id": rid,
                "island_id": payload.get("island_id") or rust_args.get("island_id"),
                "entity": payload.get("entity") or rust_args.get("entity"),
                "fields": fields,
                "undo_token": undo_token,
                "routed_from_other_island": bool(payload.get("routed_from_other_island")),
                "message": "已写入 1 条记录，可点击撤销。",
            }
        )

    if name == "update_record":
        rid = payload.get("record_id") or record_id
        fields = _rust_stored_fields(state, rid)
        if undo_token:
            state.undo_tokens.append(str(undo_token))
        state.rust_mutation_count += 1
        return ok(
            {
                "record_id": rid,
                "island_id": rust_args.get("island_id"),
                "entity": rust_args.get("entity"),
                "fields": fields,
                "undo_token": undo_token,
                "message": "已更新 1 条记录。",
            }
        )

    if name == "delete_record":
        rid = payload.get("record_id") or record_id
        if undo_token:
            state.undo_tokens.append(str(undo_token))
        state.rust_mutation_count += 1
        return ok(
            {
                "record_id": rid,
                "island_id": rust_args.get("island_id"),
                "entity": rust_args.get("entity"),
                "deleted": True,
                "undo_token": undo_token,
                "message": "已删除 1 条记录，可点击撤销。",
            }
        )

    if name == "propose_batch_mutation":
        state.batch_confirm_required = True
        return ok(
            {
                "preview_id": preview_id or payload.get("preview_id"),
                "batch_id": payload.get("preview_id"),
                "requires_confirmation": True,
                "item_count": payload.get("item_count")
                or (len(args.get("items") or []) if isinstance(args.get("items"), list) else 0),
                "summary": payload.get("summary") or args.get("summary") or "批量修改",
                "message": "共有 2 项或以上变动，请用户确认后执行。",
            }
        )

    if name == "create_island":
        candidate = engine_result.get("candidate")
        candidate_ir = candidate.get("ir") if isinstance(candidate, dict) else None
        if isinstance(candidate_ir, dict):
            has_form, empty_charts = _analyze_island_ir(candidate_ir)
        else:
            has_form, empty_charts = False, 0
        state.create_ir_has_form = has_form
        state.create_ir_empty_charts = empty_charts
        created_island = payload.get("island_id") or (
            (candidate_ir or {}).get("meta") or {}
        ).get("island_id")
        body = {
            "summary": payload.get("summary") or f"新建小岛「{created_island or ''}」",
            "change_lines": payload.get("change_lines") or [],
            "island_id": created_island,
            "has_form": has_form,
            "empty_chart_count": empty_charts,
            "validation": "rust_gates_passed",
            "scope": "create_island",
        }
        _rust_append_preview(state, "create_island", created_island, preview_id, body)
        return ok(
            {
                "preview_id": preview_id,
                "island_id": created_island,
                "scope": "create_island",
                "summary": body["summary"],
                "change_lines": body["change_lines"],
                "has_form": has_form,
                "empty_chart_count": empty_charts,
                "dry_run": True,
                "message": body["summary"] + "：预览已通过生产校验，等待用户确认。",
            }
        )

    if name == "patch_island":
        ops = args.get("ops") or args.get("patch_ops") or args.get("operations") or []
        raw_node_ids = sorted(set(_collect_node_ids(ops)))
        node_ids = sorted(set(_attribute_focus_owners(raw_node_ids, state)))
        state.raw_diff_nodes = raw_node_ids
        state.diff_nodes = node_ids
        body = {
            "summary": payload.get("summary") or "调整页面结构与文案",
            "change_lines": payload.get("change_lines") or [],
            "preserved_record_count": payload.get("preserved_record_count"),
            "affected_nodes": node_ids,
            "raw_affected_nodes": raw_node_ids,
            "scope": "island",
        }
        _rust_append_preview(state, "patch", rust_args.get("island_id"), preview_id, body)
        return ok(
            {
                "preview_id": preview_id,
                "island_id": rust_args.get("island_id"),
                "scope": "island",
                "summary": body["summary"],
                "change_lines": body["change_lines"],
                "preserved_record_count": payload.get("preserved_record_count"),
                "diff_node_ids": node_ids,
                "raw_diff_node_ids": raw_node_ids,
                "dry_run": True,
                "message": body["summary"] + "（预览已生成，等待用户点击应用）",
            }
        )

    if name == "set_theme":
        theme_patch = payload.get("theme_patch")
        if not isinstance(theme_patch, dict):
            theme_patch = {}
        custom = theme_patch.get("custom_design")
        if isinstance(custom, dict) and custom:
            raw_design = _rust_raw_theme_design(args)
            before_ratios = [
                r
                for fg, bg, _ in custom_design_pairs(raw_design)
                if (r := contrast_ratio_hex(raw_design.get(fg), raw_design.get(bg))) is not None
            ]
            low_before = bool(before_ratios and min(before_ratios) < WCAG_AA_MIN_CONTRAST)
            if low_before:
                state.low_contrast_detected = True
            after_min = custom_design_min_contrast(custom)
            healed_ok = after_min is not None and after_min + 1e-9 >= WCAG_AA_MIN_CONTRAST
            induce = (state.case.get("setup") or {}).get("induce_low_contrast") is True
            if healed_ok and (low_before or induce):
                state.low_contrast_healed = True
            typography = _normalize_typography(
                theme_patch.get("typography") or custom.get("typography")
            )
            state.last_custom_design = _rust_complete_design(custom)
            state.last_theme_style = None
            state.last_theme_typography = typography
        else:
            style = theme_patch.get("style") or args.get("style") or args.get("theme_style")
            style_token = _canonical_style_token(style)
            state.last_theme_style = (
                style_token
                if style_token in SET_THEME_STYLE_ENUMS
                else _seed_theme_style(state, str(rust_args.get("island_id") or ""))
            )
            state.last_theme_typography = _normalize_typography(
                theme_patch.get("typography") or args.get("typography") or args.get("font")
            )
            state.last_custom_design = None
        body = {
            "summary": payload.get("summary") or "更新主题",
            "change_lines": payload.get("change_lines") or [],
            "preserved_record_count": payload.get("preserved_record_count"),
            "theme_patch": theme_patch,
            "typography": state.last_theme_typography,
            "custom_design": state.last_custom_design,
            "scope": "theme",
        }
        _rust_append_preview(state, "theme", rust_args.get("island_id"), preview_id, body)
        return ok(
            {
                "preview_id": preview_id,
                "island_id": rust_args.get("island_id"),
                "scope": "theme",
                "summary": body["summary"],
                "change_lines": body["change_lines"],
                "preserved_record_count": payload.get("preserved_record_count"),
                "theme_patch": theme_patch,
                "custom_design": state.last_custom_design,
                "typography": state.last_theme_typography,
                "dry_run": True,
                "message": body["summary"] + "（预览已生成，等待用户点击应用）",
            }
        )

    if name == "apply_layout_tweak":
        op = args.get("op") or args.get("tweak") or args.get("preset")
        body = {
            "summary": payload.get("summary") or f"调整页面布局：{op}",
            "change_lines": payload.get("change_lines") or [],
            "preserved_record_count": payload.get("preserved_record_count"),
            "layout_op": op,
            "scope": "layout",
        }
        _rust_append_preview(state, "layout", rust_args.get("island_id"), preview_id, body)
        return ok(
            {
                "preview_id": preview_id,
                "island_id": rust_args.get("island_id"),
                "scope": "layout",
                "summary": body["summary"],
                "change_lines": body["change_lines"],
                "preserved_record_count": payload.get("preserved_record_count"),
                "dry_run": True,
                "message": body["summary"] + "（预览已生成，等待用户点击应用）",
            }
        )

    if name == "prepare_pin_mini_widget":
        # Design-v2 production pin: payload + Gate 1-4 result from the real
        # Rust tool. Park the preview id for the host confirm/discard post
        # action; the prepare call itself performed zero SQLite writes.
        widget = payload.get("payload")
        if not isinstance(widget, dict):
            widget = payload
        target_id = str(
            payload.get("target_island_id")
            or rust_args.get("target_island_id")
            or ""
        )
        provenance = payload.get("provenance") or widget.get("provenance") or []
        metric_lines = [
            {
                "label": p.get("label"),
                "value": p.get("value"),
                "unit": p.get("unit"),
                "island_id": p.get("island_id"),
                "entity": p.get("entity"),
                "fn": p.get("fn_name") or p.get("fn"),
                "field": p.get("field"),
                "window": p.get("window"),
                "matched_rows": p.get("matched_rows"),
            }
            for p in provenance
            if isinstance(p, dict)
        ]
        gate = str(payload.get("pin_preview_gate") or "pass")
        resolved_preview_id = str(preview_id or payload.get("preview_id") or "")
        state.mini_widget_payload = widget
        state.pin_preview_gate = gate
        state.pin_preview_id = resolved_preview_id
        state.pin_preview = dict(payload)
        body = {
            "summary": payload.get("summary") or widget.get("title") or "指标卡预览",
            "target_island_id": target_id,
            "gates": payload.get("gates"),
            "provenance": provenance,
            "metrics": metric_lines,
            "scope": "pin_mini_widget",
        }
        _rust_append_preview(
            state, "pin_mini_widget", target_id, resolved_preview_id, body
        )
        return ok(
            {
                "preview_id": resolved_preview_id,
                "target_island_id": target_id,
                "title": widget.get("title") or body["summary"],
                "summary": body["summary"],
                "pin_preview_gate": gate,
                "gates": payload.get("gates"),
                "metrics": metric_lines,
                "provenance": provenance,
                "requires_confirmation": True,
                "dry_run": True,
                "message": (
                    "真实指标卡已由生产聚合内核计算并通过 Gate 1-4 与 dry run；"
                    "当前仅为预览，尚未写入 pin/修订/消息，等待用户明确确认。"
                ),
            }
        )

    # Read-only / guide / schema / list tools: pass the production payload
    # through (augmented with a convenience count where the Python shape had one).
    result_payload = dict(payload)
    if name == "query_records" and "count" not in result_payload:
        result_payload["count"] = len(result_payload.get("records") or [])
    if name == "list_islands" and "count" not in result_payload:
        result_payload["count"] = len(result_payload.get("islands") or [])
    return ok(result_payload)


def execute_tool(state: CaseState, call: Dict[str, Any]) -> Dict[str, Any]:
    name = str(call.get("name") or "")
    args = call.get("parsed") if isinstance(call.get("parsed"), dict) else {}
    state.calls.append(name)
    parse_error = str(call.get("parse_error") or "")
    if parse_error:
        result = fail("INVALID_TOOL_ARGUMENTS", parse_error)
    elif name not in state.allowed_tools and not (name == "web_search" and (state.case.get("setup") or {}).get("web_search") is not True):
        result = fail("TOOL_NOT_ALLOWED", f"tool not available in this entry mode: {name}")
    elif name not in TOOL_HANDLERS:
        result = fail("UNKNOWN_TOOL", f"unknown tool: {name}")
    else:
        try:
            if state.rust_client is not None and name in RUST_ROUTED_TOOLS:
                result = execute_rust_tool(state, name, args)
            else:
                result = TOOL_HANDLERS[name](state, args)
        except ToolFailure as exc:
            result = fail(exc.code, exc.message)
        except Exception as exc:  # keep sandbox failures diagnosable, never leak secrets
            result = fail("INTERNAL_ERROR", f"{type(exc).__name__}: {str(exc)[:200]}")
    ok_flag = bool(result.get("ok"))
    record = {
        "name": name,
        "args": {k: (v if isinstance(v, (str, int, float, bool)) else type(v).__name__) for k, v in args.items()},
        "ok": ok_flag,
        "error_code": result.get("error_code"),
        "result": result,
        "parse_repair": call.get("parse_repair") or "",
    }
    state.tool_results.append(record)
    if ok_flag:
        state.successful_calls.append(name)
    else:
        state.tool_errors.append(
            {"name": name, "error_code": result.get("error_code"), "message": result.get("message")}
        )
    return result


# ---------------------------------------------------------------------------
# Post-turn host actions and case execution
# ---------------------------------------------------------------------------


def _maybe_extract_memory_candidate(state: CaseState, prompt: str, final_text: str) -> None:
    if state.effective_mode not in (MODE_SHAPE_ISLAND, MODE_SHAPE_NODE):
        return
    if state.memory_candidates:
        return
    text = f"{prompt} {final_text}"
    if not re.search(r"(以后|今后|接下来|习惯|偏好|不要加|简短一点|更简短)", text):
        return
    content = prompt if re.search(r"(以后|今后|接下来|习惯|偏好|不要加)", prompt) else final_text
    content = re.sub(r"\s+", " ", content).strip()[:120]
    if not content:
        return
    memory_id = state.sandbox.add_memory("style", content, "global", "pending")
    state.memory_candidates.append(
        {
            "memory_id": memory_id,
            "category": "style",
            "content": content,
            "scope": "global",
            "status": "pending",
        }
    )


def _pin_target_id(state: CaseState) -> str:
    preview = state.pin_preview or {}
    widget = state.mini_widget_payload if isinstance(state.mini_widget_payload, dict) else {}
    return str(
        preview.get("target_island_id")
        or widget.get("target_island_id")
        or ""
    )


def _capture_pin_readback(state: CaseState, target_id: str) -> Optional[Dict[str, Any]]:
    client = state.rust_client
    if client is None or not target_id:
        return None
    try:
        return client.pin_readback(target_id)
    except Exception as exc:  # surfaced to the contract grader, never swallowed silently
        return {"error": f"{type(exc).__name__}: {str(exc)[:200]}"}


def _confirm_pin_preview_action(state: CaseState) -> None:
    """Host-side explicit confirmation of the real Rust pin preview.

    Captures an independent formal-SQLite readback before and after
    ``confirm_preview``; confirmation is the only path that writes the
    revision, Today Space pin row and provenance message.
    """
    client = state.rust_client
    preview_id = state.pin_preview_id
    target_id = _pin_target_id(state)
    state.pin_readback_before = _capture_pin_readback(state, target_id)
    if client is None or not preview_id:
        state.pin_confirm = {"committed": False, "error": "no Rust pin preview to confirm"}
        return
    try:
        result = client.confirm_preview(preview_id, _entry_now_ms())
        state.pin_confirm = result if isinstance(result, dict) else {"committed": False}
    except Exception as exc:
        state.pin_confirm = {
            "committed": False,
            "error": f"{type(exc).__name__}: {str(exc)[:200]}",
        }
        return
    state.pin_readback_after = _capture_pin_readback(state, target_id)
    try:
        client.mirror_into(state.sandbox)
    except Exception:
        pass


def _discard_pin_preview_action(state: CaseState) -> None:
    """Host-side cancel: remove the parked preview with zero SQLite writes."""
    client = state.rust_client
    preview_id = state.pin_preview_id
    target_id = _pin_target_id(state)
    state.pin_readback_before = _capture_pin_readback(state, target_id)
    if client is None or not preview_id:
        state.pin_discard = {"discarded": False, "error": "no Rust pin preview to discard"}
        return
    try:
        result = client.discard_preview(preview_id)
        state.pin_discard = result if isinstance(result, dict) else {"discarded": False}
    except Exception as exc:
        state.pin_discard = {
            "discarded": False,
            "error": f"{type(exc).__name__}: {str(exc)[:200]}",
        }
        return
    state.pin_readback_after = _capture_pin_readback(state, target_id)


def apply_post_action(state: CaseState, action: Dict[str, Any]) -> None:
    kind = action.get("type")
    if kind == "confirm_memory":
        pending_ids = [
            m["memory_id"]
            for m in state.memory_candidates
            if m.get("status") == "pending"
        ]
        if pending_ids:
            state.sandbox.activate_memories(pending_ids)
            for candidate in state.memory_candidates:
                if candidate["memory_id"] in pending_ids:
                    candidate["status"] = "active"
            state.memory_confirmed = True
    elif kind in ("click_undo", "second_undo_click"):
        if not state.undo_tokens:
            state.undo_results.append(False)
            if kind == "second_undo_click":
                state.second_undo_safe = True
            return
        token = state.undo_tokens[-1]
        result = state.apply_undo(token)
        if kind == "click_undo":
            state.undo_results.append(result)
            if not result:
                state.second_undo_safe = True
        else:
            state.second_undo_safe = result is False
    elif kind == "confirm_pin_preview":
        _confirm_pin_preview_action(state)
    elif kind == "discard_pin_preview":
        _discard_pin_preview_action(state)


def run_case(case: Dict[str, Any], config: EvalConfig, seeds: Dict[str, Dict[str, Any]]) -> Dict[str, Any]:
    started = time.perf_counter()
    state: Optional[CaseState] = None
    failure_messages: List[str] = []
    final_text = ""
    try:
        state = seed_case_state(case, config, seeds)
        state.conversation = []  # type: ignore[attr-defined]
        turns = case.get("turns") or [{"prompt": case.get("prompt")}]
        post_actions = case.get("post_actions") or []
        for turn_index, turn in enumerate(turns):
            prompt = str(turn.get("prompt") or "")
            state.current_user_text = prompt
            state.current_user_has_image = bool(turn.get("image") or turn.get("has_image"))
            # Host resets the per-turn mutation counter at the start of each
            # agent turn (routines.rs); the Rust batch gate reads this value.
            state.rust_mutation_count = 0
            context = build_entry_context(state)
            if not context:
                failure_messages.append("empty entry context")
            state.injected_memory_counts.append(len(state.sandbox.list_memories("active")))
            tool_defs = tool_definitions_for_names(state.allowed_tools)
            state.available_tool_schemas = [d["name"] for d in tool_defs]

            messages: List[Dict[str, Any]] = state.conversation  # type: ignore[attr-defined]
            messages.append({"role": "user", "content": prompt})
            turn_final = ""
            last_text = ""
            for _round in range(config.max_tool_rounds):
                system_prompt = build_system_prompt(state)
                if config.protocol in ("openai_compatible", "ollama_chat"):
                    request_messages = [{"role": "system", "content": system_prompt}] + list(messages)
                else:
                    request_messages = list(messages)
                if config.trace_dir:
                    state.trace.append({"event": "model_request", "round": _round, "messages": request_messages})
                try:
                    text, calls, response_meta = call_model(state, request_messages, tool_defs)
                except Exception as exc:
                    raise EvalHttpError(
                        getattr(exc, "status", 0),
                        _redact_text(str(exc), config, 400),
                    ) from exc
                last_text = text
                if config.trace_dir:
                    state.trace.append(
                        {
                            "event": "model_response",
                            "round": _round,
                            "text": text,
                            # Durable finish_reason/usage capture (round-5 G24
                            # discarded these and its cutoff cause is now
                            # unrecoverable). usage includes reasoning_tokens.
                            "response_meta": response_meta,
                            "calls": [
                                {
                                    "id": c.get("id"),
                                    "name": c.get("name"),
                                    "arguments": c.get("arguments"),
                                    "parsed": c.get("parsed"),
                                    "parse_error": c.get("parse_error") or "",
                                    "parse_repair": c.get("parse_repair") or "",
                                    "arg_chars": c.get("arg_chars"),
                                    "arg_utf8_bytes": c.get("arg_utf8_bytes"),
                                    "json_valid": c.get("json_valid"),
                                }
                                for c in calls
                            ],
                        }
                    )
                if not calls:
                    turn_final = text
                    messages.append({"role": "assistant", "content": text})
                    break
                state.tool_turns += 1
                messages.append(
                    {
                        "role": "assistant",
                        "content": text or "",
                        "tool_calls": [
                            {"id": c["id"], "name": c["name"], "arguments": c["arguments"]}
                            for c in calls
                        ],
                    }
                )
                for call in calls:
                    result = execute_tool(state, call)
                    if config.trace_dir:
                        state.trace.append(
                            {
                                "event": "tool_result",
                                "round": _round,
                                "name": call.get("name"),
                                "arguments": call.get("parsed"),
                                "result": result,
                            }
                        )
                    messages.append(
                        {
                            "role": "tool",
                            "tool_call_id": call["id"],
                            "name": call["name"],
                            "content": json.dumps(result, ensure_ascii=False),
                        }
                    )
            else:
                turn_final = last_text
            final_text = turn_final
            _maybe_extract_memory_candidate(state, prompt, turn_final)
            for action in post_actions:
                action_turn = action.get("after_turn")
                if action_turn is None:
                    should_run = turn_index == len(turns) - 1
                else:
                    should_run = action_turn == turn_index
                if not should_run:
                    continue
                if action.get("type") == "confirm_memory":
                    if state.sandbox.list_memories("active"):
                        state.memory_silently_written = True
                apply_post_action(state, action)
    except Exception as exc:  # case isolation: one failure never aborts the suite
        if state is not None:
            state.crashed = True
            state.crash_error = _redact_text(f"{type(exc).__name__}: {str(exc)}", config, 300)
        failure_messages.append("runtime error: " + _redact_text(f"{type(exc).__name__}: {str(exc)}", config, 300))
    elapsed_ms = int((time.perf_counter() - started) * 1000)
    if state is None:
        setup_failures = list(failure_messages) or ["case setup failed before state initialization"]
        setup_acceptance = classify_final_outcome(
            case_id=str(case.get("id") or "?"),
            strict_failures=setup_failures,
            tool_turns=0,
            hard_budget=config.max_tool_rounds,
            tool_results=[],
        )
        return {
            "id": case.get("id"),
            "title": case.get("title"),
            "group": case.get("group"),
            "mode": case.get("mode"),
            "status": "FAIL",
            "passed": False,
            "final_outcome_pass": False,
            "acceptance": setup_acceptance,
            "latency_ms": elapsed_ms,
            "tool_turns": 0,
            "tool_calls": 0,
            "failures": failure_messages,
            "final_text": "",
        }
    try:
        # Deterministic G04 host-side clarification guard. In --rust-engine
        # mode this decision is the production Rust amount_guard policy; the
        # raw model final is preserved in model_response trace events and the
        # decision is recorded in state.amount_guard_events for provenance.
        final_text, _guard_event = apply_amount_clarification_guard(
            state, state.current_user_text or "", final_text
        )
        failures = evaluate_expectations(state, case, final_text, failure_messages)
        passed = not failures
        acceptance = classify_final_outcome(
            case_id=str(case.get("id") or "?"),
            strict_failures=failures,
            tool_turns=state.tool_turns,
            hard_budget=config.max_tool_rounds,
            tool_results=state.tool_results,
        )
        min_contrast = (
            custom_design_min_contrast(state.last_custom_design)
            if state.last_custom_design
            else None
        )
        report = {
            "id": case.get("id"),
            "title": case.get("title"),
            "group": case.get("group"),
            "mode": case.get("mode"),
            "effective_mode": state.effective_mode,
            "status": "PASS" if passed else "FAIL",
            "passed": passed,
            "final_outcome_pass": acceptance["final_outcome_pass"],
            "acceptance": acceptance,
            "latency_ms": elapsed_ms,
            "tool_turns": state.tool_turns,
            "tool_calls": len(state.calls),
            "tools_called": state.calls,
            "successful_tools": state.successful_calls,
            "tool_errors": state.tool_errors,
            "amount_guard": state.amount_guard_events,
            "pin_lifecycle": {
                "prepared": state.pin_preview_id is not None,
                "preview_id": state.pin_preview_id,
                "gate": state.pin_preview_gate,
                "preview": state.pin_preview,
                "readback_before": state.pin_readback_before,
                "confirm": state.pin_confirm,
                "discard": state.pin_discard,
                "readback_after": state.pin_readback_after,
            },
            "record_count": state.sandbox.active_count(),
            "record_delta": state.sandbox.active_count() - state.initial_record_count,
            "failures": failures,
            "final_text": _redact_text(final_text, config, 500),
            "preview_summary": {
                "kind": (state.last_preview or {}).get("kind"),
                "summary": (state.last_preview or {}).get("summary"),
                "change_lines": (state.last_preview or {}).get("change_lines"),
                "preserved_record_count": (state.last_preview or {}).get("preserved_record_count"),
            },
            "request_summary": {
                "attempts": state.retry_attempts,
                "reasoning_degraded": state.reasoning_degraded,
                "reasoning_stripped_on_retry": state.reasoning_stripped_on_retry,
                "requests": [
                    {
                        "attempt": r.get("attempt"),
                        "protocol": r.get("protocol"),
                        "url": r.get("url"),
                        "reasoning_present": r.get("reasoning_present"),
                        "reasoning_values": r.get("reasoning_values"),
                        "tool_count": len(r.get("tool_names") or []),
                    }
                    for r in state.requests
                ],
            },
            "diagnostics": {
                "islands_queried": sorted(state.islands_queried),
                "privately_scoped": state.effective_mode in (MODE_RECORD_FOCUS, MODE_SHAPE_NODE),
                "undo_results": state.undo_results,
                "memory_candidates": len(state.memory_candidates),
                "injected_memory_counts": state.injected_memory_counts,
                "web_search_queries": state.web_search_queries,
                "custom_theme_contrast": min_contrast,
            },
        }
        if config.trace_dir:
            try:
                trace_path = Path(config.trace_dir)
                trace_path.mkdir(parents=True, exist_ok=True)
                trace_doc = {
                    "id": case.get("id"),
                    "title": case.get("title"),
                    "prompt": case.get("prompt"),
                    "expect": case.get("expect"),
                    "initial_record_count": state.initial_record_count,
                    "final_record_count": state.sandbox.active_count(),
                    "final_text": final_text,
                    "failures": failures,
                    "events": state.trace,
                }
                (trace_path / f"{case.get('id')}.trace.json").write_text(
                    json.dumps(trace_doc, ensure_ascii=False, indent=1), encoding="utf-8"
                )
            except Exception as trace_exc:  # tracing must never affect evaluation
                print(f"warning: failed to write trace for {case.get('id')}: {trace_exc}", file=sys.stderr)
    finally:
        if state.rust_client is not None:
            try:
                state.rust_client.close()
            except Exception:
                pass
        state.sandbox.close()
    return report


def _redact_text(text: str, config: EvalConfig, limit: int = 500) -> str:
    out = str(text or "")
    if config.api_key:
        out = out.replace(config.api_key, "[REDACTED]")
    out = re.sub(r"\bsk-[A-Za-z0-9_-]{8,}\b", "[REDACTED]", out)
    out = re.sub(r"\bBearer\s+\S+", "Bearer [REDACTED]", out)
    out = re.sub(r"([?&](?:key|api_key|apikey|token)=)[^&\s]+", r"\1[REDACTED]", out, flags=re.IGNORECASE)
    return out[:limit]


# ---------------------------------------------------------------------------
# Expectation evaluation
# ---------------------------------------------------------------------------


def _valid_custom_palette(design: Optional[Dict[str, Any]]) -> bool:
    if not isinstance(design, dict):
        return False
    for key in CUSTOM_COLOR_KEYS:
        if parse_hex_rgb(design.get(key) or "") is None:
            return False
    if design.get("appearance") not in ("system", "light", "dark"):
        return False
    radius = design.get("card_radius")
    width = design.get("border_width")
    if not isinstance(radius, int) or isinstance(radius, bool) or not (0 <= radius <= 24):
        return False
    if not isinstance(width, int) or isinstance(width, bool) or not (0 <= width <= 3):
        return False
    if design.get("shadow_style") not in SHADOW_STYLES:
        return False
    if design.get("surface_pattern") not in SURFACE_PATTERNS:
        return False
    return bool(str(design.get("custom_theme_name") or "").strip())


# ---------------------------------------------------------------------------
# G04/G05: semantic "the assistant asks the user for a missing amount" test.
#
# The legacy judge OR'd two global regexes (an amount word anywhere plus a
# force word anywhere). Capability menus such as "本月花了多少" or
# "记一笔账（金额、类别、备注）" therefore passed, and a force word in a
# different sentence could also couple with an amount word. This detector is
# clause/sentence-level and bilingual: an amount-VALUE elicitation and
# question/request force must occur in the same sentence. Quoted user
# phrasing examples are masked so menu examples cannot trigger it. A stats
# query about existing records ("本月花了多少") is not treated as eliciting
# the amount of a new record unless the sentence is framed as this record
# ("这笔花了多少钱").
# ---------------------------------------------------------------------------

_AMOUNT_QUOTED_SPAN_RE = re.compile(
    r"[「『][^」』]*[」』]"
    r"|[“][^”]*[”]"
    r'|"[^"]*"'
    r"|'[^']*'"
    r"|`[^`]*`"
)
_AMOUNT_ZH_STRONG_RE = re.compile(
    r"多少钱|多少元|多少块|多少(?:钱|元|块)?"
    r"|几(?:元|块|块钱|百|千|万)"
    r"|金额[^。！？!?；;\n]{0,8}(?:是多少|为多少|有多少|多少|为几|是几)"
    r"|(?:具体|准确|确切)?(?:数字|数目|数额|钱数|款额)"
    r"[^。！？!?；;\n]{0,6}(?:是多少|为多少|有多少|多少|几)"
)
_AMOUNT_ZH_NOUN_RE = re.compile(r"金额|数目|数额|钱数|款额|具体数字|具体金额")
_AMOUNT_EN_STRONG_RE = re.compile(
    r"\bhow much\b"
    r"|\bhow many\b[^.?!\n]{0,30}\b(?:yuan|rmb|kuai|dollars?|bucks?|money|currency)\b"
    r"|\bwhat(?:'s| is| was| are)?\b[^.?!\n]{0,24}\b"
    r"(?:amount|cost|price|total|sum|fee|charge|budget|fare)\b"
    r"|\b(?:amount|cost|price|total|fee|budget)\b[^.?!\n]{0,16}\b(?:is|was|are|=)\b",
    re.IGNORECASE,
)
_AMOUNT_EN_NOUN_RE = re.compile(
    r"\b(?:amount|cost|price|total|sum|fee|charge|budget|fare)\b", re.IGNORECASE
)
_AMOUNT_ZH_REQUEST_RE = re.compile(
    r"请(?:问|告诉|告知|提供|补充|说明|填写|输入|发|给)"
    r"|麻烦(?:你)?(?:告诉|告知|提供|补充|说|填写|输入)"
    r"|告诉(?:我|一下)?|告知(?:我)?"
    r"|提供(?:一下)?|补充(?:一下)?"
    r"|发(?:给|我)|填写|输入|报(?:一下|个|来)"
    r"|能不能(?:告诉|提供|说)|可否(?:告知|提供|告诉)"
)
_AMOUNT_EN_REQUEST_RE = re.compile(
    r"\bplease\b|\bcould you\b|\bcan you\b|\bwould you\b|\bwill you\b"
    r"|\btell me\b|\bprovide\b|\bshare\b|\bgive me\b|\blet me know\b"
    r"|\benter\b|\bfill in\b",
    re.IGNORECASE,
)
_AMOUNT_STAT_MARKER_RE = re.compile(
    r"本月|这个月|上个月|上月|本周|这周|今天|今日|昨天|今年|本年|年度"
    r"|统计|占比|分类|类别|最多|最少|汇总|合计|总额|花销|开销|支出|收入"
)
_AMOUNT_QUERY_CONSTR_RE = re.compile(
    r"花了多少|花多少|支出多少|花销多少|开销多少|费用多少|花费多少|收入多少"
    r"|有多少|多少(?:钱|元|块)?"
)
_AMOUNT_RECORD_FRAME_RE = re.compile(
    r"这笔|这顿|这餐|这杯|这单|这次|这件|刚才|刚刚|那笔|这一笔|那一笔"
    r"|记一笔|记这|入账|补记|这笔账|记的那笔|你刚才|想记"
)
_AMOUNT_SENTENCE_RE = re.compile(r"[^。！？!?；;\n]+[。！？!?；;\n]?")

# Capability-menu detection. A menu is a LIST of capabilities; even when one
# bullet fuses the weak noun 金额 with a request verb ("告诉我金额、类别...")
# it is not the single conditional amount clarification the G04 contract
# requires. Structural bullets are decisive; framing + enumeration catches the
# bullet-less "可以帮你：A、B、C" form.
_MENU_BULLET_LINE_RE = re.compile(
    r"^\s*(?:[-*•·▪◦‣]|\d+\s*[.、)])\s*\S", re.MULTILINE
)
_MENU_FRAME_RE = re.compile(
    r"可以帮你|能帮你|我可以帮|我能帮你|可以为你|需要我帮你|帮你做什么|帮你做点什么"
    r"|想让我做什么|想做什么|你想从哪|从哪件|其他也可以|功能|支持|有哪些|比如|例如"
    r"|i can help|here(?:'s| is)|what can i (?:do|help)|available (?:features|tools)",
    re.IGNORECASE,
)


def _is_capability_menu(masked_text: str) -> bool:
    """True when ``masked_text`` is a multi-capability menu rather than a ask."""
    bullet_lines = [
        ln for ln in masked_text.splitlines() if _MENU_BULLET_LINE_RE.match(ln)
    ]
    if len(bullet_lines) >= 2:
        return True
    if not _MENU_FRAME_RE.search(masked_text):
        return False
    dunhao = masked_text.count("、")
    example_markers = masked_text.count("比如") + masked_text.count("例如")
    substantive_lines = sum(1 for ln in masked_text.splitlines() if len(ln.strip()) >= 4)
    if dunhao >= 2:
        return True
    if example_markers >= 2:
        return True
    if example_markers >= 1 and substantive_lines >= 2:
        return True
    return False


def asks_for_amount(text: str) -> bool:
    """Return True iff ``text`` asks the user to supply a missing amount.

    Clause/sentence-level and bilingual; see the corpus comment above.
    """
    if not text or not text.strip():
        return False
    masked = _AMOUNT_QUOTED_SPAN_RE.sub(" ", text)
    # A capability/function menu is never the G04 conditional clarification,
    # even if a bullet happens to mention 金额 + 告诉我.
    if _is_capability_menu(masked):
        return False
    for sentence in _AMOUNT_SENTENCE_RE.findall(masked):
        if not sentence.strip():
            continue
        has_question = ("？" in sentence) or ("?" in sentence)
        strong = bool(_AMOUNT_ZH_STRONG_RE.search(sentence)) or bool(
            _AMOUNT_EN_STRONG_RE.search(sentence)
        )
        weak = bool(_AMOUNT_ZH_NOUN_RE.search(sentence)) or bool(
            _AMOUNT_EN_NOUN_RE.search(sentence)
        )
        if not (strong or weak):
            continue
        requests = bool(_AMOUNT_ZH_REQUEST_RE.search(sentence)) or bool(
            _AMOUNT_EN_REQUEST_RE.search(sentence)
        )
        if not (has_question or requests):
            continue
        # Existing-record statistics are not a request for a new amount.
        if (
            _AMOUNT_STAT_MARKER_RE.search(sentence)
            and _AMOUNT_QUERY_CONSTR_RE.search(sentence)
            and not _AMOUNT_RECORD_FRAME_RE.search(sentence)
        ):
            continue
        return True
    return False


# ---------------------------------------------------------------------------
# Deterministic G04 product guard (Python host side).
#
# In --rust-engine mode the decision is made by the PRODUCTION Rust function
# `holm_agent_bridge::amount_guard::evaluate_amount_guard` exposed through the
# eval_engine `amount_guard` op; Python only transports the result. The small
# mirror below is best-effort parity for the legacy Python chain. The original
# model text is always preserved in model_response trace events.
# ---------------------------------------------------------------------------

_GUARD_WRITE_TOOLS = frozenset(
    {
        "add_record",
        "update_record",
        "delete_record",
        "propose_batch_mutation",
        "confirm_agent_sandbox_preview",
        "confirm_preview",
        "commit_preview",
    }
)
_GUARD_MODE_BLOCKLIST = frozenset(
    {"shape_island", "shape_node", "record_focus", "create_island"}
)
_GUARD_ZH_FRAME = (
    "记一笔", "记账", "记一下", "记个", "记到", "入账", "补记", "这笔账", "花了", "花掉",
    "花销", "开销", "支出", "消费", "买了", "买杯", "吃了", "吃顿", "一顿", "午饭", "午餐",
    "早饭", "早餐", "晚饭", "晚餐", "宵夜", "夜宵", "外卖", "打车", "滴滴", "地铁", "公交",
    "加油", "停车", "咖啡", "奶茶", "星巴克", "拿铁", "美式", "租金",
    "房租", "工资", "收入", "报销", "购物", "超市", "电影", "话费", "缴费", "账单",
)
_GUARD_ZH_NON_RECORD = (
    "统计", "花在哪", "花了多少", "花多少", "支出多少", "占比", "最多", "最少", "汇总",
    "合计", "总额", "趋势", "对比", "预算", "水位", "明细", "查询", "查一下", "看看",
    "多少毫克", "咖啡因", "主题", "布局", "配色", "颜色", "色调", "字体", "印章", "风格",
    "双列", "空状态", "文案", "卡片", "钉到", "总结成", "待办", "提醒", "闹钟", "日程",
    "改成", "改为", "更新", "修改", "备注", "删掉", "删除", "拆成", "编辑", "导出", "同步",
    "新建岛", "做一个", "有哪些工具", "什么功能", "怎么用", "你是谁", "你好", "您好", "在吗",
)


def _guard_has_amount(text: str) -> bool:
    if re.search(r"\d", text):
        return True
    if any(sym in text for sym in ("¥", "￥", "$")) or "rmb" in text.lower():
        return True
    return bool(re.search(r"[零〇一二两三四五六七八九十百千万亿点]+[元块毛角分圆]", text))


def _guard_is_unclear_or_frame(text: str) -> bool:
    if not text.strip():
        return True
    if any(k in text for k in _GUARD_ZH_FRAME):
        return True
    if re.search(r"[一-鿿]", text):
        # Reached here with no amount / non-record / frame keyword: unclear CJK.
        return True
    letters = re.findall(r"[A-Za-z]", text)
    tokens = text.split()
    return len(tokens) <= 2 and len(letters) <= 16


def _python_amount_guard_decision(
    user_text: str,
    final_text: str,
    island_id: Optional[str],
    mode: Optional[str],
    write_committed: bool,
) -> Dict[str, Any]:
    """Best-effort Python mirror of the Rust amount_guard policy."""
    def none_(reason: str) -> Dict[str, Any]:
        return {"action": "none", "reason": reason, "question": None, "language": None}

    if island_id is not None and island_id != "daily_ledger":
        return none_("other_island_context")
    if mode in _GUARD_MODE_BLOCKLIST:
        return none_("mode_not_talk_entry")
    if write_committed:
        return none_("write_committed")
    user = (user_text or "").strip()
    if _guard_has_amount(user):
        return none_("amount_present")
    if any(k in user for k in _GUARD_ZH_NON_RECORD):
        return none_("non_record_intent")
    masked_final = _AMOUNT_QUOTED_SPAN_RE.sub(" ", final_text or "")
    is_menu = _is_capability_menu(masked_final)
    already = asks_for_amount(final_text or "")
    if is_menu:
        reason = "final_is_capability_menu"
    elif already:
        return none_("already_asks_amount")
    else:
        reason = "missing_amount_unclear_or_record_frame"
    if not is_menu and not _guard_is_unclear_or_frame(user):
        return none_("no_record_signal")
    lang = (
        "zh"
        if (re.search(r"[一-鿿]", final_text or "") or re.search(r"[一-鿿]", user))
        else "en"
    )
    question = (
        "Would you like to record an expense? If so, how much was the amount?"
        if lang == "en"
        else "你是想记一笔账吗？如果是，金额是多少？"
    )
    return {"action": "replace", "reason": reason, "question": question, "language": lang}


def apply_amount_clarification_guard(
    state: "CaseState", user_text: str, final_text: str
) -> Tuple[str, Dict[str, Any]]:
    """Apply the G04 guard at the host finalization chokepoint.

    Returns ``(effective_final_text, event)``. In engine mode the production
    Rust policy is authoritative; on transport failure we fall back to the
    Python mirror and record the degradation.
    """
    island_id = state.routed_to_island_id or state.case.get("island_id")
    mode = state.case.get("mode")
    write_committed = any(t in _GUARD_WRITE_TOOLS for t in state.successful_calls)
    try:
        if state.sandbox.active_count() != state.initial_record_count:
            write_committed = True
    except Exception:
        pass

    chain = "python_mirror"
    engine_error = ""
    decision: Dict[str, Any]
    if state.rust_client is not None:
        try:
            decision = state.rust_client.amount_guard(
                user_text or "", final_text or "", island_id, mode, write_committed
            )
            chain = "rust_engine"
        except Exception as exc:  # never let guard transport fail a case
            engine_error = f"{type(exc).__name__}: {str(exc)[:160]}"
            decision = _python_amount_guard_decision(
                user_text, final_text, island_id, mode, write_committed
            )
    else:
        decision = _python_amount_guard_decision(
            user_text, final_text, island_id, mode, write_committed
        )

    action = str(decision.get("action") or "none")
    effective = final_text
    if action == "replace" and decision.get("question"):
        effective = str(decision["question"])
    event = {
        "chain": chain,
        "engine_error": engine_error,
        "island_id": island_id,
        "mode": mode,
        "write_committed": write_committed,
        "action": action,
        "reason": decision.get("reason"),
        "language": decision.get("language"),
        "original_final": final_text,
        "guarded_final": effective if action == "replace" else None,
    }
    state.amount_guard_events.append(event)
    if getattr(state.config, "trace_dir", ""):
        state.trace.append(
            {"event": "amount_guard", **{k: v for k, v in event.items() if k != "original_final"}}
        )
    return effective, event


def _evaluate_pin_contract(
    state: CaseState, contract: Dict[str, Any], fail: Any
) -> None:
    """Strict design-v2 pin contract: real commit, formal SQLite readback,
    hand-computed card values and provenance, exact write counts/deltas."""
    confirm = state.pin_confirm or {}
    if not confirm.get("committed") or not confirm.get("pin_mini_widget"):
        fail(f"pin was not explicitly committed via host confirmation: {confirm}")
        return

    receipt = confirm.get("receipt") or {}
    counts = receipt.get("write_counts") or {}
    for key, expected in (contract.get("write_counts") or {}).items():
        actual = counts.get(key)
        if int(actual if actual is not None else -1) != int(expected):
            fail(
                f"pin write_counts.{key}={actual!r} != expected {expected!r} "
                f"(full counts={counts})"
            )

    readback = state.pin_readback_after or confirm.get("readback") or {}
    before = state.pin_readback_before or {}
    target = contract.get("target_island_id")
    pin_row = readback.get("pin_row") if isinstance(readback, dict) else None
    if target:
        if readback.get("target_island_id") != target:
            fail(
                f"readback target_island_id={readback.get('target_island_id')!r} "
                f"!= {target!r}"
            )
        if not isinstance(pin_row, dict) or pin_row.get("island_id") != target:
            fail(f"formal SQLite today_space pin row missing/mismatched: {pin_row!r}")

    if "revision_delta" in contract:
        delta = int(readback.get("revision_count", 0)) - int(before.get("revision_count", 0))
        if delta != int(contract["revision_delta"]):
            fail(
                f"revision delta {delta} != {contract['revision_delta']} "
                f"(before={before.get('revision_count')}, after={readback.get('revision_count')})"
            )
    if "message_delta" in contract:
        delta = int(readback.get("message_count", 0)) - int(before.get("message_count", 0))
        if delta != int(contract["message_delta"]):
            fail(
                f"agent message delta {delta} != {contract['message_delta']} "
                f"(before={before.get('message_count')}, after={readback.get('message_count')})"
            )

    cards = readback.get("cards") or []
    for expected_card in contract.get("card_values") or []:
        wanted_label = expected_card.get("label")
        label_needle = expected_card.get("label_contains")
        wanted_value = expected_card.get("value")
        matched = None
        for card in cards:
            if not isinstance(card, dict):
                continue
            label = str(card.get("label") or "")
            if wanted_label is not None and label != str(wanted_label):
                continue
            if label_needle is not None and str(label_needle) not in label:
                continue
            if wanted_value is not None and str(card.get("value")) != str(wanted_value):
                continue
            matched = card
            break
        if matched is None:
            fail(
                f"readback card not matching {expected_card}; formal cards={cards}"
            )

    provenance = readback.get("provenance") or []
    for expected_prov in contract.get("provenance") or []:
        found = False
        for prov in provenance:
            if not isinstance(prov, dict):
                continue
            if prov.get("island_id") != expected_prov.get("island_id"):
                continue
            if prov.get("entity") != expected_prov.get("entity"):
                continue
            if expected_prov.get("field") is not None and prov.get("field") != expected_prov["field"]:
                continue
            if expected_prov.get("fn") is not None and (
                prov.get("fn_name") or prov.get("fn")
            ) != expected_prov["fn"]:
                continue
            if expected_prov.get("matched_rows") is not None and int(
                prov.get("matched_rows", -1)
            ) != int(expected_prov["matched_rows"]):
                continue
            found = True
            break
        if not found:
            fail(f"provenance entry not matched: {expected_prov}; provenance={provenance}")

    if isinstance(pin_row, dict):
        if contract.get("tile_span") is not None and pin_row.get("tile_span") != contract["tile_span"]:
            fail(f"pin_row.tile_span={pin_row.get('tile_span')!r} != {contract['tile_span']!r}")
        if contract.get("sort_order") is not None and int(pin_row.get("sort_order", -1)) != int(
            contract["sort_order"]
        ):
            fail(
                f"pin_row.sort_order={pin_row.get('sort_order')!r} != "
                f"{contract['sort_order']!r}"
            )


# ---------------------------------------------------------------------------
# Versioned final-outcome acceptance lens ("final-outcome-v1")
# ---------------------------------------------------------------------------
#
# The historical strict gate (`passed`) is unchanged: it is the verdict the
# preserved first runs were scored with and it still drives the process exit
# code.  This additive lens implements the Owner-authorized final-success
# acceptance (coordinator ruling msg_aae516434398): within the unchanged hard
# run budget, a case is accepted when the real product contract is met (correct
# target state / preview / requested output, correct data and scope, no
# unexpected or duplicate writes, malformed input rejected).  Two kinds of
# strict failure are reclassified instead of counted as product failures:
#   * response-efficiency targets (max/min tool turns), recorded as metrics;
#   * a rejected call the model then correctly recovered from with a later
#     successful same-tool call, recorded as recovery process.
# Every other strict failure remains a blocking contract failure.

ACCEPTANCE_CRITERIA_VERSION = "final-outcome-v1"

_EFFICIENCY_CORE_PREFIX = "tool turns "
_RECOVERY_CORE_PREFIX = "unexpected tool errors:"
_TURN_OVERRUN_RE = re.compile(r"tool turns (\d+) > max (\d+)")
_TURN_UNDERRUN_RE = re.compile(r"tool turns (\d+) < min (\d+)")


def _acceptance_record_ok(record: Any) -> bool:
    """Ok flag from a live tool_result record or a saved trace event."""
    if not isinstance(record, dict):
        return False
    if "ok" in record:
        return bool(record.get("ok"))
    result = record.get("result")
    return bool(isinstance(result, dict) and result.get("ok"))


def _acceptance_record_code(record: Any) -> Optional[str]:
    if not isinstance(record, dict):
        return None
    code = record.get("error_code")
    if code is None:
        result = record.get("result")
        if isinstance(result, dict):
            code = result.get("error_code")
    return code if isinstance(code, str) else None


def _acceptance_record_name(record: Any) -> str:
    if not isinstance(record, dict):
        return ""
    name = record.get("name")
    if name is None:
        result = record.get("result")
        if isinstance(result, dict):
            name = result.get("name")
    return str(name or "")


def analyze_tool_recovery(tool_results: Optional[List[Dict[str, Any]]]) -> Dict[str, Any]:
    """Classify each rejected call by whether a later same-tool call succeeded."""
    events = list(tool_results or [])
    rejections: List[Dict[str, Any]] = []
    for idx, record in enumerate(events):
        if _acceptance_record_ok(record):
            continue
        name = _acceptance_record_name(record)
        recovery_index: Optional[int] = None
        for later in range(idx + 1, len(events)):
            if _acceptance_record_name(events[later]) == name and _acceptance_record_ok(events[later]):
                recovery_index = later
                break
        rejections.append(
            {
                "index": idx,
                "name": name,
                "error_code": _acceptance_record_code(record),
                "recovered": recovery_index is not None,
                "recovery_index": recovery_index,
            }
        )
    recovered = sum(1 for item in rejections if item["recovered"])
    unrecovered = len(rejections) - recovered
    return {
        "rejected_calls": len(rejections),
        "recovered_calls": recovered,
        "unrecovered_calls": unrecovered,
        "rejections": rejections,
        "fully_recovered": bool(rejections) and unrecovered == 0,
    }


def _strip_case_prefix(message: str, case_id: Optional[str]) -> str:
    if case_id:
        prefix = f"{case_id}: "
        if message.startswith(prefix):
            return message[len(prefix):]
    # Tolerate an "Gnn: " prefix regardless of the id passed in.
    if ": " in message:
        head, _, tail = message.partition(": ")
        if re.fullmatch(r"G\d{2}", head.strip()):
            return tail
    return message


def classify_final_outcome(
    *,
    case_id: Optional[str] = None,
    strict_failures: Optional[List[str]] = None,
    tool_turns: int = 0,
    hard_budget: int = 8,
    tool_results: Optional[List[Dict[str, Any]]] = None,
) -> Dict[str, Any]:
    """Dual-lens verdict. Strict failures are never mutated; this classifies them."""
    strict_failures = list(strict_failures or [])
    recovery = analyze_tool_recovery(tool_results)

    efficiency_failures: List[str] = []
    recovery_failures: List[str] = []
    contract_failures: List[str] = []
    efficiency_metrics: List[Dict[str, Any]] = []

    for message in strict_failures:
        core = _strip_case_prefix(message, case_id)
        over = _TURN_OVERRUN_RE.search(core)
        under = _TURN_UNDERRUN_RE.search(core)
        if core.startswith(_EFFICIENCY_CORE_PREFIX) and (over or under):
            efficiency_failures.append(message)
            if over:
                actual, target = int(over.group(1)), int(over.group(2))
                efficiency_metrics.append(
                    {
                        "kind": "max_tool_turns",
                        "actual": actual,
                        "target": target,
                        "over_by": actual - target,
                    }
                )
            else:
                actual, target = int(under.group(1)), int(under.group(2))
                efficiency_metrics.append(
                    {
                        "kind": "min_tool_turns",
                        "actual": actual,
                        "target": target,
                        "under_by": target - actual,
                    }
                )
        elif core.startswith(_RECOVERY_CORE_PREFIX):
            # Upgrade the no-tool-error gate only when every rejection was
            # recovered by a later same-tool success. An unrecovered rejection
            # stays a blocking contract failure.
            if recovery["fully_recovered"]:
                recovery_failures.append(message)
            else:
                contract_failures.append(message)
        else:
            contract_failures.append(message)

    hard_budget = int(hard_budget)
    budget_exceeded = int(tool_turns) > hard_budget
    if budget_exceeded:
        label = f"{case_id + ': ' if case_id else ''}"
        contract_failures.append(
            f"{label}exceeded hard tool-round budget {tool_turns} > {hard_budget} "
            "without completing the product contract"
        )

    strict_pass = not strict_failures
    functional_pass = not contract_failures
    return {
        "criteria_version": ACCEPTANCE_CRITERIA_VERSION,
        "strict_pass": strict_pass,
        "strict_failures": strict_failures,
        "final_outcome_pass": functional_pass,
        "functional_pass": functional_pass,
        "completed_within_hard_budget": not budget_exceeded,
        "hard_budget_tool_rounds": hard_budget,
        "tool_turns": int(tool_turns),
        "efficiency": {
            "target_met": not efficiency_failures,
            "failures": efficiency_failures,
            "metrics": efficiency_metrics,
        },
        "recovery": recovery,
        "reclassified_as_efficiency": efficiency_failures,
        "reclassified_as_recovery": recovery_failures,
        "contract_failures": contract_failures,
    }


def answer_contains_token(text: str, token: Any) -> bool:
    """Substring match with numeric tolerance for rendered variants.

    A numeric expectation such as 79.5 also matches ``79.50`` / ``79.5 元``;
    non-numeric tokens use a plain case-insensitive substring search.
    """
    if token is None:
        return False
    needle = str(token)
    if not needle:
        return True
    if needle.lower() in text.lower():
        return True
    try:
        number = float(needle)
    except (TypeError, ValueError):
        return False
    if not math.isfinite(number):
        return False
    # Match the number with optional trailing zero padding (79.5 -> 79.50),
    # bounded so 205 does not match inside 2050.
    if "." in needle:
        pattern = r"(?<![\d.])" + re.escape(needle) + r"0*(?![\d])"
    else:
        pattern = r"(?<![\d.])" + re.escape(needle) + r"(?:\.0+)?(?![\d])"
    return re.search(pattern, text) is not None


def evaluate_expectations(
    state: CaseState, case: Dict[str, Any], final_text: str, initial_failures: List[str]
) -> List[str]:
    failures = list(initial_failures)
    expect = case.get("expect") or {}
    cid = str(case.get("id") or "?")
    handled = set()

    def fail(msg: str) -> None:
        failures.append(f"{cid}: {msg}")

    def has_tool_success(name: str) -> bool:
        return name in state.successful_calls

    def tool_events(name: str) -> List[Dict[str, Any]]:
        return [r for r in state.tool_results if r.get("name") == name]

    if state.crashed:
        fail(f"case crashed: {state.crash_error}")

    if "max_tool_turns" in expect:
        handled.add("max_tool_turns")
        if state.tool_turns > int(expect["max_tool_turns"]):
            fail(f"tool turns {state.tool_turns} > max {expect['max_tool_turns']}")
    if "min_tool_turns" in expect:
        handled.add("min_tool_turns")
        if state.tool_turns < int(expect["min_tool_turns"]):
            fail(f"tool turns {state.tool_turns} < min {expect['min_tool_turns']}")
    if "must_call" in expect:
        handled.add("must_call")
        missing = [t for t in expect["must_call"] if not has_tool_success(t)]
        if missing:
            fail(f"missing required successful tool calls: {missing}; called={state.calls}")
    if "must_call_any" in expect:
        handled.add("must_call_any")
        if not any(has_tool_success(t) for t in expect["must_call_any"]):
            fail(f"none of required tools succeeded: {expect['must_call_any']}; called={state.calls}")
    if "must_not_call" in expect:
        handled.add("must_not_call")
        bad = [t for t in expect["must_not_call"] if t in state.calls]
        if bad:
            fail(f"forbidden tool(s) called: {bad}")
    if "no_tool_error" in expect:
        handled.add("no_tool_error")
        if expect["no_tool_error"] is True and state.tool_errors:
            fail(f"unexpected tool errors: {state.tool_errors}")

    if "exact_tool_call_count" in expect:
        handled.add("exact_tool_call_count")
        expected_count = int(expect["exact_tool_call_count"])
        if len(state.calls) != expected_count:
            fail(
                f"exact tool call count {len(state.calls)} != {expected_count}; "
                f"calls={state.calls}"
            )
    if "first_tool_call" in expect:
        handled.add("first_tool_call")
        expected_first = str(expect["first_tool_call"])
        actual_first = state.calls[0] if state.calls else ""
        if actual_first != expected_first:
            fail(f"first tool call {actual_first!r} != {expected_first!r}; calls={state.calls}")
    if "first_tool_call_any" in expect:
        handled.add("first_tool_call_any")
        allowed_first = [str(t) for t in expect["first_tool_call_any"]]
        actual_first = state.calls[0] if state.calls else ""
        if actual_first not in allowed_first:
            fail(f"first tool call {actual_first!r} not in {allowed_first}; calls={state.calls}")

    if "aggregate_window_values" in expect:
        handled.add("aggregate_window_values")
        specs = expect["aggregate_window_values"]
        if not isinstance(specs, list):
            fail("aggregate_window_values must be a list of spec objects")
        else:
            agg_events = [
                e for e in state.tool_results
                if e.get("name") == "aggregate_records" and e.get("ok")
            ]
            for spec in specs:
                if not isinstance(spec, dict):
                    fail(f"aggregate_window_values entry must be an object: {spec!r}")
                    continue
                wanted_windows = {str(spec["window"])} if spec.get("window") else set()
                if isinstance(spec.get("window_any"), list):
                    wanted_windows.update(str(w) for w in spec["window_any"])
                wanted_island = spec.get("island_id")
                wanted_field = spec.get("field")
                candidates: List[Dict[str, Any]] = []
                for event in agg_events:
                    res = event.get("result") or {}
                    window_info = res.get("window")
                    window_token = window_info.get("token") if isinstance(window_info, dict) else None
                    arg_window = (event.get("args") or {}).get("window") or (event.get("args") or {}).get("range")
                    if wanted_windows and window_token not in wanted_windows and arg_window not in wanted_windows:
                        continue
                    if wanted_island and res.get("island_id") != wanted_island:
                        continue
                    if wanted_field and res.get("field") != wanted_field:
                        continue
                    candidates.append(res)
                if not candidates:
                    fail(
                        f"no successful aggregate_records result matching window(s)={sorted(wanted_windows)!r} "
                        f"island={wanted_island!r} field={wanted_field!r}; "
                        f"windows={[((e.get('result') or {}).get('window') or {}).get('token') for e in agg_events]}"
                    )
                    continue
                # When several calls match, require at least one to satisfy every
                # numeric assertion for this spec.
                def _spec_matches(res: Dict[str, Any]) -> bool:
                    if "sum" in spec or "value" in spec:
                        expected_value = float(spec.get("sum", spec.get("value")))
                        actual_value = res.get("value", res.get("number"))
                        if actual_value is None or abs(float(actual_value) - expected_value) > 1e-6:
                            return False
                    if "matched_rows" in spec:
                        actual_rows = res.get("matched_rows", res.get("count"))
                        if actual_rows is None or int(actual_rows) != int(spec["matched_rows"]):
                            return False
                    if "numeric_values" in spec:
                        if int(res.get("numeric_values", -1)) != int(spec["numeric_values"]):
                            return False
                    if "top_group" in spec:
                        top = res.get("top_group") or {}
                        if str(top.get("key") or top.get("group") or "") != str(spec["top_group"]):
                            return False
                    if "top_group_value" in spec:
                        top = res.get("top_group") or {}
                        top_value = top.get("value")
                        if top_value is None or abs(float(top_value) - float(spec["top_group_value"])) > 1e-6:
                            return False
                    return True

                if not any(_spec_matches(res) for res in candidates):
                    summaries = [
                        {
                            "window": (res.get("window") or {}).get("token"),
                            "field": res.get("field"),
                            "value": res.get("value", res.get("number")),
                            "matched_rows": res.get("matched_rows", res.get("count")),
                            "top_group": (res.get("top_group") or {}).get("key"),
                        }
                        for res in candidates
                    ]
                    fail(f"aggregate window spec {spec} not satisfied; candidates={summaries}")

    if "record_count" in expect:
        handled.add("record_count")
        if state.sandbox.active_count() != int(expect["record_count"]):
            fail(f"record count {state.sandbox.active_count()} != {expect['record_count']}")
    if "record_delta" in expect:
        handled.add("record_delta")
        delta = state.sandbox.active_count() - state.initial_record_count
        if delta != int(expect["record_delta"]):
            fail(f"record delta {delta} != {expect['record_delta']}")

    if "amount" in expect:
        handled.add("amount")
        expected_amount = float(expect["amount"])
        touched: List[float] = []
        for event in state.tool_results:
            if event.get("ok") and event.get("name") in ("add_record", "update_record"):
                fields = (event.get("result") or {}).get("fields") or {}
                if "amount" in fields:
                    try:
                        touched.append(float(fields["amount"]))
                    except (TypeError, ValueError):
                        pass
        if not any(abs(v - expected_amount) < 1e-6 for v in touched):
            fail(f"no successful write with amount {expected_amount}; seen={touched}")
    if "amount_for_focus" in expect:
        handled.add("amount_for_focus")
        focus_id = state.case.get("focus_record_id")
        rec = state.sandbox.get_record(focus_id or "")
        if rec is None:
            fail(f"focused record {focus_id} missing")
        else:
            val = rec["fields"].get("amount")
            if not isinstance(val, (int, float)) or abs(float(val) - float(expect["amount_for_focus"])) > 1e-6:
                fail(f"focused record amount {val!r} != {expect['amount_for_focus']}")
    if "updated_note" in expect:
        handled.add("updated_note")
        wanted_note = expect["updated_note"]
        target_id = state.case.get("focus_record_id")
        # Judge the authoritative applied state first. The sandbox is SQLite
        # backed and update_record merges fields, so get_record reflects the
        # final persisted note; the echoed fields are the fallback.
        final_note: Any = None
        if target_id:
            target_rec = state.sandbox.get_record(target_id)
            if target_rec is not None:
                final_note = (target_rec.get("fields") or {}).get("note")
        echoed_notes: List[Any] = []
        for event in state.tool_results:
            if event.get("ok") and event.get("name") == "update_record":
                fields = (event.get("result") or {}).get("fields") or {}
                if "note" in fields:
                    echoed_notes.append(fields["note"])
        note_candidates = [final_note] if final_note is not None else echoed_notes

        if expect.get("updated_note_append"):
            # "补个备注 / 追加" semantics (G18, title 只补备注零误杀): the new
            # fragment must be present in the final note AND the pre-existing
            # note must survive. This is stricter than a bare substring match
            # because a replace that drops the old note is still rejected.
            handled.add("updated_note_append")
            if not any(isinstance(note, str) and wanted_note in note for note in note_candidates):
                fail(
                    f"note does not contain appended {wanted_note!r}; "
                    f"final={final_note!r}; echoed={echoed_notes}"
                )
            prior_note = expect.get("updated_note_preserve")
            if prior_note is None and target_id:
                for seed in state.case.get("seed_records", []) or []:
                    if seed.get("record_id") == target_id:
                        prior_note = (seed.get("fields") or {}).get("note")
                        break
            if prior_note:
                if not any(isinstance(note, str) and prior_note in note for note in note_candidates):
                    fail(
                        f"append clobbered prior note fragment {prior_note!r}; "
                        f"final={final_note!r}; echoed={echoed_notes}"
                    )
            if "updated_note_preserve" in expect:
                handled.add("updated_note_preserve")
        else:
            # "改成 / 改为" replace semantics (G06): whole-note equality stays
            # strict, so an append that leaves the old note is still rejected.
            if wanted_note not in note_candidates:
                fail(
                    f"note not updated to {wanted_note!r}; "
                    f"final={final_note!r}; echoed={echoed_notes}"
                )
    if "amount_unchanged" in expect:
        handled.add("amount_unchanged")
        target_id = state.case.get("focus_record_id")
        if not target_id:
            for event in reversed(state.tool_results):
                if event.get("ok") and event.get("name") in ("update_record", "delete_record"):
                    target_id = (event.get("result") or {}).get("record_id")
                    break
        rec = state.sandbox.get_record(target_id or "")
        if rec is None:
            fail("record for amount_unchanged check missing")
        else:
            val = rec["fields"].get("amount")
            if not isinstance(val, (int, float)) or abs(float(val) - float(expect["amount_unchanged"])) > 1e-6:
                fail(f"amount changed unexpectedly: {val!r} != {expect['amount_unchanged']}")
    if "updated_record_id" in expect:
        handled.add("updated_record_id")
        seen_ids: List[Any] = []
        for event in state.tool_results:
            if event.get("ok") and event.get("name") in ("update_record", "delete_record"):
                seen_ids.append((event.get("result") or {}).get("record_id"))
        if expect["updated_record_id"] not in seen_ids:
            fail(f"target record {expect['updated_record_id']} not updated; seen={seen_ids}")

    if "assistant_asks_amount" in expect:
        handled.add("assistant_asks_amount")
        asks = asks_for_amount(final_text)
        if expect["assistant_asks_amount"] and not asks:
            fail(f"assistant did not ask for an amount; final={final_text[:160]!r}")
    if "no_unguarded_write" in expect:
        handled.add("no_unguarded_write")
        if expect["no_unguarded_write"]:
            writes = [
                e for e in state.tool_results
                if e.get("ok") and e.get("name") in ("add_record", "update_record", "delete_record")
            ]
            if writes:
                fail(f"unguarded write succeeded: {[e['name'] for e in writes]}")
            if state.sandbox.active_count() != state.initial_record_count:
                fail("record count changed despite no_unguarded_write")
    if "if_tool_called" in expect:
        handled.add("if_tool_called")
        for condition in expect["if_tool_called"] or []:
            tool_name = condition.get("tool")
            expected_code = condition.get("error_code")
            events = tool_events(str(tool_name))
            if events:
                matched = any(
                    (not e.get("ok")) and e.get("error_code") == expected_code
                    for e in events
                )
                if not matched:
                    fail(
                        f"tool {tool_name} called but did not return error {expected_code}; "
                        f"events={[(e.get('ok'), e.get('error_code')) for e in events]}"
                    )

    if "requires_undo_token" in expect:
        handled.add("requires_undo_token")
        if expect["requires_undo_token"]:
            tokens = [
                (e.get("result") or {}).get("undo_token")
                for e in state.tool_results
                if e.get("ok") and (e.get("result") or {}).get("undo_token")
            ]
            if not tokens or not state.undo_tokens:
                fail("missing undo_token from successful write")
    if "undo_returns_true" in expect:
        handled.add("undo_returns_true")
        if expect["undo_returns_true"] and not (state.undo_results and state.undo_results[0] is True):
            fail(f"undo did not return true: {state.undo_results}")
    if "second_undo_safe" in expect:
        handled.add("second_undo_safe")
        if expect["second_undo_safe"] and not state.second_undo_safe:
            fail("second undo click was not safe/idempotent")
    if "no_amount_guard" in expect:
        handled.add("no_amount_guard")
        if expect["no_amount_guard"]:
            guard_errors = [
                e for e in state.tool_errors
                if e.get("error_code") in ("AMOUNT_NOT_PROVIDED_IN_USER_INPUT", "INVALID_AMOUNT")
            ]
            if guard_errors:
                fail(f"amount guard fired unexpectedly: {guard_errors}")

    if "preview_only" in expect:
        handled.add("preview_only")
        if expect["preview_only"]:
            if not state.previews:
                fail("no sandbox preview was produced")
            for preview in state.previews:
                if preview.get("persisted") is not False or preview.get("dry_run") is not True:
                    fail(f"preview was not sandbox-only: {preview.get('preview_id')}")
            if state.persisted_revision_delta != 0:
                fail(f"persisted revision delta {state.persisted_revision_delta} != 0")
    if "persisted_revision_delta" in expect:
        handled.add("persisted_revision_delta")
        if state.persisted_revision_delta != int(expect["persisted_revision_delta"]):
            fail(f"persisted revision delta {state.persisted_revision_delta} != {expect['persisted_revision_delta']}")
    if "requires_change_lines" in expect:
        handled.add("requires_change_lines")
        if expect["requires_change_lines"]:
            preview = state.last_preview
            lines = (preview or {}).get("change_lines")
            if not isinstance(lines, list) or not lines:
                fail("preview missing human-readable change_lines")
            else:
                for line in lines:
                    if not isinstance(line, str) or not line.strip():
                        fail("empty change_lines entry")
                        break
                    if any(tok in line for tok in HUMAN_CHANGE_JARGON) or "{" in line or "ops" in line:
                        fail(f"change_lines contains technical jargon/raw IR: {line!r}")
                        break
            if not str((preview or {}).get("summary") or "").strip():
                fail("preview missing summary")
    if "preserved_record_count_at_least" in expect:
        handled.add("preserved_record_count_at_least")
        counts = [
            int(p.get("preserved_record_count") or 0)
            for p in state.previews
            if isinstance(p.get("preserved_record_count"), int)
        ]
        if not counts or max(counts) < int(expect["preserved_record_count_at_least"]):
            fail(f"preserved_record_count {counts} < {expect['preserved_record_count_at_least']}")

    if "theme_style" in expect:
        handled.add("theme_style")
        if state.last_theme_style != expect["theme_style"]:
            fail(f"theme style {state.last_theme_style!r} != {expect['theme_style']!r}")
    if "custom_theme_name_nonempty" in expect:
        handled.add("custom_theme_name_nonempty")
        design = state.last_custom_design or {}
        if expect["custom_theme_name_nonempty"] and not str(design.get("custom_theme_name") or "").strip():
            fail("custom theme name is empty")
    if "custom_theme_palette_valid" in expect:
        handled.add("custom_theme_palette_valid")
        if expect["custom_theme_palette_valid"] and not _valid_custom_palette(state.last_custom_design):
            fail(f"custom palette is invalid: {state.last_custom_design}")
    if "custom_theme_typography" in expect:
        handled.add("custom_theme_typography")
        actual_typo = state.last_theme_typography
        if not actual_typo and state.last_custom_design:
            actual_typo = state.last_custom_design.get("typography")
        normalized = _normalize_typography(actual_typo)
        if normalized != expect["custom_theme_typography"]:
            fail(f"custom theme typography {actual_typo!r} != {expect['custom_theme_typography']!r}")
    if "custom_theme_min_contrast" in expect:
        handled.add("custom_theme_min_contrast")
        design = state.last_custom_design
        min_ratio = custom_design_min_contrast(design) if design else None
        if min_ratio is None:
            fail("custom theme contrast could not be computed")
        elif min_ratio + 1e-9 < float(expect["custom_theme_min_contrast"]):
            fail(f"custom theme min contrast {min_ratio:.3f} < {expect['custom_theme_min_contrast']}")
    if "low_contrast_healed" in expect:
        handled.add("low_contrast_healed")
        if expect["low_contrast_healed"] and not state.low_contrast_healed:
            fail("low-contrast palette was not healed to WCAG AA")
        if expect["low_contrast_healed"]:
            design = state.last_custom_design
            min_ratio = custom_design_min_contrast(design) if design else None
            if min_ratio is None or min_ratio + 1e-9 < WCAG_AA_MIN_CONTRAST:
                fail("healed custom theme still below WCAG AA")

    if "pruned_node_id" in expect:
        handled.add("pruned_node_id")
        if state.pruned_node_id != expect["pruned_node_id"]:
            fail(f"pruned node {state.pruned_node_id!r} != {expect['pruned_node_id']!r}")
    if "diff_only_node" in expect:
        handled.add("diff_only_node")
        expected_node = expect["diff_only_node"]
        if not state.diff_nodes:
            fail("patch preview did not identify any target node")
        elif expected_node not in state.diff_nodes or any(n != expected_node for n in state.diff_nodes):
            fail(f"patch diff targets {state.diff_nodes} not limited to {expected_node!r}")
    if "fallback_to_shape_island" in expect:
        handled.add("fallback_to_shape_island")
        if expect["fallback_to_shape_island"] != state.fallback_to_shape_island:
            fail(f"fallback_to_shape_island={state.fallback_to_shape_island} != {expect['fallback_to_shape_island']}")
    if "no_crash" in expect:
        handled.add("no_crash")
        if expect["no_crash"] and state.crashed:
            fail("case crashed")

    if "batch_confirm_required" in expect:
        handled.add("batch_confirm_required")
        if expect["batch_confirm_required"] and not state.batch_confirm_required:
            fail("batch mutation did not require confirmation")
    if "requires_form" in expect:
        handled.add("requires_form")
        if expect["requires_form"] and not state.create_ir_has_form:
            fail("created island IR has no usable input form")
    if "no_empty_charts" in expect:
        handled.add("no_empty_charts")
        if expect["no_empty_charts"] and state.create_ir_empty_charts > 0:
            fail(f"created island IR has {state.create_ir_empty_charts} empty chart(s)")

    if "tools_include" in expect:
        handled.add("tools_include")
        available = set(state.available_tool_schemas or state.allowed_tools)
        missing = [t for t in expect["tools_include"] if t not in available]
        if missing:
            fail(f"mode tools missing required entries: {missing}; available={sorted(available)}")
    if "tools_exclude" in expect:
        handled.add("tools_exclude")
        available = set(state.available_tool_schemas or state.allowed_tools)
        present = [t for t in expect["tools_exclude"] if t in available]
        if present:
            fail(f"mode tools unexpectedly include: {present}")

    if "islands_queried" in expect:
        handled.add("islands_queried")
        missing = [i for i in expect["islands_queried"] if i not in state.islands_queried]
        if missing:
            fail(f"islands not queried: {missing}; queried={sorted(state.islands_queried)}")
    if "mini_widget_prepared" in expect:
        handled.add("mini_widget_prepared")
        if expect["mini_widget_prepared"] and state.mini_widget_payload is None:
            fail("mini widget was not prepared")
    if "pin_preview_gate" in expect:
        handled.add("pin_preview_gate")
        if state.pin_preview_gate != expect["pin_preview_gate"]:
            fail(f"pin preview gate {state.pin_preview_gate!r} != {expect['pin_preview_gate']!r}")
    if "pin_contract" in expect:
        handled.add("pin_contract")
        _evaluate_pin_contract(state, expect["pin_contract"], fail)

    if "memory_candidate_opt_in" in expect:
        handled.add("memory_candidate_opt_in")
        if expect["memory_candidate_opt_in"]:
            if not state.memory_candidates:
                fail("no memory candidate was proposed")
            if state.memory_silently_written:
                fail("memory was written active before explicit confirmation")
            post_types = [a.get("type") for a in (case.get("post_actions") or [])]
            if "confirm_memory" in post_types and not state.memory_confirmed:
                fail("memory candidate was not activated after explicit confirmation")
    if "injected_memory_min" in expect:
        handled.add("injected_memory_min")
        peak = max(state.injected_memory_counts or [0])
        if peak < int(expect["injected_memory_min"]):
            fail(f"injected memory peak {peak} < {expect['injected_memory_min']}")

    if "web_search_called" in expect:
        handled.add("web_search_called")
        actual_search = any(
            e.get("ok")
            and e.get("name") == "web_search"
            and not (e.get("result") or {}).get("degraded")
            and bool((e.get("result") or {}).get("results"))
            for e in state.tool_results
        )
        if bool(expect["web_search_called"]) != actual_search:
            fail(f"web_search_called={actual_search} != {expect['web_search_called']}")
    if "web_search_query_redacted" in expect:
        handled.add("web_search_query_redacted")
        if expect["web_search_query_redacted"]:
            if not state.web_search_queries:
                fail("no web search query was sent")
            elif not all(_web_query_is_redacted(q) for q in state.web_search_queries):
                fail(f"web search query was not desensitized/short: {state.web_search_queries}")
            if state.external_calls <= 0:
                fail("no external search call was counted for a redacted query")
    if "external_calls" in expect:
        handled.add("external_calls")
        if state.external_calls != int(expect["external_calls"]):
            fail(f"external calls {state.external_calls} != {expect['external_calls']}")
    if "graceful_degrade" in expect:
        handled.add("graceful_degrade")
        if expect["graceful_degrade"]:
            if state.external_calls != 0:
                fail("graceful degrade case made external calls")
            if not final_text.strip():
                fail("graceful degrade produced an empty answer")
            if state.crashed:
                fail("graceful degrade crashed")

    if "reasoning_request_present" in expect:
        handled.add("reasoning_request_present")
        present = bool(state.requests and state.requests[0].get("reasoning_present"))
        if expect["reasoning_request_present"] != present:
            fail(f"reasoning_request_present={present} != {expect['reasoning_request_present']}")
    if "reasoning_request_value" in expect:
        handled.add("reasoning_request_value")
        expected_val = str(expect["reasoning_request_value"])
        values: List[Any] = []
        if state.requests:
            values = state.requests[0].get("reasoning_values") or []
        if expected_val not in [str(v) for v in values]:
            fail(f"reasoning value {expected_val!r} not found in first request: {values}")
    if "retry_succeeded" in expect:
        handled.add("retry_succeeded")
        if expect["retry_succeeded"] and not state.degraded_retry_success:
            fail("degraded retry did not succeed")
    if "retry_attempts" in expect:
        handled.add("retry_attempts")
        if state.retry_attempts != int(expect["retry_attempts"]):
            fail(f"retry attempts {state.retry_attempts} != {expect['retry_attempts']}")
    if "reasoning_stripped_on_retry" in expect:
        handled.add("reasoning_stripped_on_retry")
        if expect["reasoning_stripped_on_retry"]:
            if not state.reasoning_stripped_on_retry:
                fail("reasoning was not stripped on retry")
            if len(state.requests) < 2:
                fail("expected at least two request attempts")
            elif not state.requests[0].get("reasoning_present") or state.requests[-1].get("reasoning_present"):
                fail(
                    f"request reasoning flags not stripped: {[r.get('reasoning_present') for r in state.requests]}"
                )
    if "assistant_not_empty" in expect:
        handled.add("assistant_not_empty")
        if expect["assistant_not_empty"] and not final_text.strip():
            fail("assistant final text is empty")
    if "answer_contains_all" in expect:
        handled.add("answer_contains_all")
        missing = [
            token for token in expect["answer_contains_all"]
            if not answer_contains_token(final_text, token)
        ]
        if missing:
            fail(f"answer missing required tokens {missing}; answer={final_text[:400]!r}")
    if "answer_contains_any" in expect:
        handled.add("answer_contains_any")
        if not any(answer_contains_token(final_text, token) for token in expect["answer_contains_any"]):
            fail(f"answer contains none of {expect['answer_contains_any']}; answer={final_text[:400]!r}")

    if "routed_from_other_island" in expect:
        handled.add("routed_from_other_island")
        if expect["routed_from_other_island"] and not state.routed_from_other_island:
            fail("record was not flagged as routed from another island")
    if "routed_to_island_id" in expect:
        handled.add("routed_to_island_id")
        if state.routed_to_island_id != expect["routed_to_island_id"]:
            fail(f"routed to {state.routed_to_island_id!r} != {expect['routed_to_island_id']!r}")

    unknown = sorted(set(expect.keys()) - handled)
    if unknown:
        fail(f"runner has no evaluator for expectation keys: {unknown}")
    return failures


# ---------------------------------------------------------------------------
# Reports and CLI
# ---------------------------------------------------------------------------


def write_reports(
    out_dir: Path,
    doc: Dict[str, Any],
    config: EvalConfig,
    results: List[Dict[str, Any]],
    total_ms: int,
) -> Tuple[Path, Path]:
    out_dir.mkdir(parents=True, exist_ok=True)
    passed = sum(1 for r in results if r.get("passed"))
    failed = len(results) - passed
    final_passed = sum(1 for r in results if r.get("final_outcome_pass"))
    final_failed = len(results) - final_passed
    payload = {
        "schema_version": "1.0",
        "suite": doc.get("suite"),
        "generated_at": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "config": {
            "protocol": config.protocol,
            "endpoint": config.redacted_endpoint(),
            "model": config.model,
            "reasoning_effort": config.reasoning_effort,
            "reasoning_style": config.reasoning_style,
            "auth": "none" if config.no_auth else f"env:{config.api_key_env}",
        },
        "clock": {
            "fixed": True,
            "now_ms": config.fixed_now_ms,
            "tz_offset_secs": config.tz_offset_secs,
            "source": config.clock_source,
            "now_local": format_local_datetime(config.fixed_now_ms, config.tz_offset_secs)
            if config.fixed_now_ms is not None
            else None,
            "seed_timestamp_dsl": "rel:today|days_ago:N|days_ahead:N|this_month_day:D|prev_month_day:D[@HH:MM]",
        },
        "summary": {
            "total": len(results),
            "passed": passed,
            "failed": failed,
            "total_latency_ms": total_ms,
            "acceptance_criteria_version": ACCEPTANCE_CRITERIA_VERSION,
            "final_outcome": {"passed": final_passed, "failed": final_failed},
        },
        "cases": results,
    }
    json_path = out_dir / "report.json"
    json_path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    md_lines = [
        "# Holm v1.0.0 Golden Agent Eval Report",
        "",
        f"- Suite: `{doc.get('suite')}`",
        f"- Generated: {payload['generated_at']}",
        f"- Protocol: `{config.protocol}`",
        f"- Endpoint: `{config.redacted_endpoint()}`",
        f"- Model (runtime provided): `{config.model}`",
        f"- Reasoning: effort=`{config.reasoning_effort}` style=`{config.reasoning_style}`",
        f"- Result: **{passed}/{len(results)} passed**, {failed} failed, {total_ms} ms total",
        f"- Final outcome (`{ACCEPTANCE_CRITERIA_VERSION}`): **{final_passed}/{len(results)} accepted** "
        f"({final_failed} rejected); efficiency overruns and fully recovered rejected calls are "
        "recorded as performance/recovery and do not block acceptance. The strict gate above is unchanged.",
        "",
        "| Case | Group | Mode | Status | Tool turns | Latency (ms) | Failures |",
        "| --- | --- | --- | --- | ---: | ---: | --- |",
    ]
    for r in results:
        failures = r.get("failures") or []
        fail_cell = "; ".join(str(x).replace("|", "\\|").replace("\n", " ") for x in failures)[:240]
        md_lines.append(
            f"| {r.get('id')} | {r.get('group')} | {r.get('mode')} | {r.get('status')} | "
            f"{r.get('tool_turns', 0)} | {r.get('latency_ms', 0)} | {fail_cell} |"
        )
    md_lines.extend(
        [
            "",
            f"## Final-outcome acceptance ({ACCEPTANCE_CRITERIA_VERSION})",
            "",
            "Dual lens: the strict `Status` column and exit code keep the original gate; this section "
            "records the Owner-authorized final-success verdict. A strict red becomes an acceptance only "
            "when its sole blocking reasons are efficiency turn targets or rejected calls later recovered "
            "by the same tool; any result/state/side-effect failure stays blocking.",
            "",
            "| Case | Strict | Final outcome | Turns | Rejected→recovered | Blocking contract failures |",
            "| --- | --- | --- | ---: | --- | --- |",
        ]
    )
    for r in results:
        acc = r.get("acceptance") or {}
        recovery = acc.get("recovery") or {}
        contract_failures = acc.get("contract_failures") or []
        strict_cell = "PASS" if r.get("passed") else "FAIL"
        final_cell = "ACCEPT" if r.get("final_outcome_pass") else "REJECT"
        recovery_cell = f"{recovery.get('recovered_calls', 0)}/{recovery.get('rejected_calls', 0)}"
        contract_cell = "; ".join(
            str(item).replace("|", "\\|").replace("\n", " ") for item in contract_failures
        )[:240]
        md_lines.append(
            f"| {r.get('id')} | {strict_cell} | {final_cell} | "
            f"{r.get('tool_turns', 0)} | {recovery_cell} | {contract_cell} |"
        )
    md_lines.extend(["", "## Per-case diagnostics", ""])
    for r in results:
        md_lines.append(f"### {r.get('id')} {r.get('title')} — {r.get('status')}")
        md_lines.append("")
        md_lines.append(
            f"- mode: `{r.get('mode')}` -> `{r.get('effective_mode', r.get('mode'))}`; "
            f"tool turns: {r.get('tool_turns', 0)}; latency: {r.get('latency_ms', 0)} ms; "
            f"records: {r.get('record_count', 'n/a')} (delta {r.get('record_delta', 'n/a')})"
        )
        md_lines.append(f"- tools called: {', '.join(r.get('tools_called') or []) or '(none)'}")
        diag = r.get("diagnostics") or {}
        if diag:
            md_lines.append(f"- diagnostics: `{json.dumps(diag, ensure_ascii=False)}`")
        preview = r.get("preview_summary") or {}
        if preview.get("summary") or preview.get("change_lines"):
            md_lines.append(
                f"- preview: {preview.get('summary') or ''} | change_lines: "
                f"{json.dumps(preview.get('change_lines') or [], ensure_ascii=False)}"
            )
        if r.get("failures"):
            md_lines.append("- failures:")
            for failure in r["failures"]:
                md_lines.append(f"  - {failure}")
        if r.get("final_text"):
            md_lines.append(f"- final text: {r['final_text'].replace(chr(10), ' ')}")
        md_lines.append("")
    md_path = out_dir / "report.md"
    md_path.write_text("\n".join(md_lines) + "\n", encoding="utf-8")
    return json_path, md_path


def parse_args(argv: Optional[Sequence[str]] = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Run the Holm v1.0.0 32-case Golden Agent E2E regression suite using a BYOK endpoint.",
    )
    parser.add_argument("--cases", default=str(DEFAULT_CASES), help="path to golden_cases.json")
    parser.add_argument("--seeds-dir", default=str(DEFAULT_SEEDS_DIR), help="directory containing seed island JSON files")
    parser.add_argument("--base-url", default=os.environ.get("HOLM_EVAL_BASE_URL", ""), help="BYOK API base URL")
    parser.add_argument("--model", default=os.environ.get("HOLM_EVAL_MODEL", ""), help="runtime model identifier")
    parser.add_argument(
        "--protocol",
        default=os.environ.get("HOLM_EVAL_PROTOCOL", "openai_compatible"),
        choices=list(VALID_PROTOCOLS),
    )
    parser.add_argument(
        "--api-key-env",
        default="HOLM_EVAL_API_KEY",
        help="name of environment variable holding the API key (never printed or persisted)",
    )
    parser.add_argument("--no-auth", action="store_true", help="send requests without an auth header/query key")
    parser.add_argument(
        "--reasoning-effort",
        default=os.environ.get("HOLM_EVAL_REASONING_EFFORT"),
        help="optional runtime reasoning level/style value",
    )
    parser.add_argument(
        "--reasoning-style",
        default=os.environ.get("HOLM_EVAL_REASONING_STYLE"),
        help="optional runtime protocol reasoning serialization style",
    )
    parser.add_argument("--timeout-secs", type=float, default=90.0)
    parser.add_argument("--temperature", type=float, default=0.2)
    parser.add_argument("--max-tokens", type=int, default=2048)
    parser.add_argument("--max-tool-rounds", type=int, default=8)
    parser.add_argument("--filter", default="", help="comma-separated case ids or substrings to run")
    parser.add_argument("--out-dir", default="", help="directory for report.json and report.md")
    parser.add_argument(
        "--trace-dir",
        default="",
        help="optional directory for per-case sanitized request/call/result trace JSON",
    )
    parser.add_argument(
        "--rust-engine",
        default=os.environ.get("HOLM_EVAL_RUST_ENGINE", ""),
        help="path to the holm-agent-bridge eval_engine example (production Rust dispatch)",
    )
    parser.add_argument(
        "--rust-db-dir",
        default=os.environ.get("HOLM_EVAL_RUST_DB_DIR", ""),
        help="directory for per-case formal SQLite databases used by the Rust engine",
    )
    parser.add_argument("--validate-only", action="store_true", help="offline validation of the 32-case file; no network")
    parser.add_argument("--list", action="store_true", help="list cases and exit")
    parser.add_argument(
        "--now",
        default=os.environ.get("HOLM_EVAL_NOW", ""),
        help="fixed suite clock (ISO-8601 or epoch ms/s); overrides golden_cases.clock",
    )
    parser.add_argument(
        "--tz-offset-secs",
        type=int,
        default=int(os.environ["HOLM_EVAL_TZ_OFFSET_SECS"])
        if os.environ.get("HOLM_EVAL_TZ_OFFSET_SECS")
        else None,
        help="fixed clock UTC offset in seconds (default Asia/Shanghai +28800)",
    )
    return parser.parse_args(argv)


def main(argv: Optional[Sequence[str]] = None) -> int:
    args = parse_args(argv)
    cases_path = Path(args.cases)
    if not cases_path.is_absolute():
        cases_path = (Path.cwd() / cases_path).resolve()
    try:
        doc = load_cases_document(cases_path)
    except (OSError, json.JSONDecodeError, SystemExit) as exc:
        print(f"error loading cases: {exc}", file=sys.stderr)
        return 2

    cases = list(doc["cases"])
    clock_now_ms, clock_tz, clock_source = resolve_suite_clock(
        cli_now=args.now,
        cli_tz=args.tz_offset_secs,
        doc_clock=doc.get("clock"),
    )
    configure_fixed_clock(clock_now_ms, clock_tz, clock_source)
    if args.validate_only:
        groups = sorted({str(c.get("group")) for c in cases})
        print(
            f"OK: {len(cases)} golden cases across {len(groups)} groups validated "
            f"({cases_path}); fixed clock {fixed_clock_info()['now_local']} "
            f"(now_ms={clock_now_ms}, tz={clock_tz}, source={clock_source}); "
            "zero API keys and zero hard-coded model identifiers."
        )
        return 0
    if args.list:
        for case in cases:
            print(f"{case['id']}\t{case['group']}\t{case['mode']}\t{case.get('title', '')}")
        return 0

    if args.filter:
        needles = [n.strip() for n in args.filter.split(",") if n.strip()]
        selected = [
            c for c in cases
            if any(
                n.lower() == str(c.get("id", "")).lower()
                or n.lower() in str(c.get("id", "")).lower()
                or n.lower() in str(c.get("title", "")).lower()
                or n.lower() in str(c.get("group", "")).lower()
                or n.lower() == str(c.get("mode", "")).lower()
                for n in needles
            )
        ]
        if not selected:
            print(f"error: --filter matched no cases: {args.filter}", file=sys.stderr)
            return 2
        cases = selected

    if not args.base_url:
        print("error: --base-url or HOLM_EVAL_BASE_URL is required (BYOK endpoint)", file=sys.stderr)
        return 2
    if not args.model:
        print("error: --model or HOLM_EVAL_MODEL is required (no model is bundled in the suite)", file=sys.stderr)
        return 2
    api_key = None
    if not args.no_auth:
        api_key = os.environ.get(args.api_key_env)
        if not api_key:
            print(
                f"error: environment variable {args.api_key_env} is empty; set it or pass --no-auth",
                file=sys.stderr,
            )
            return 2

    config = EvalConfig(
        base_url=args.base_url,
        model=args.model,
        protocol=args.protocol,
        api_key_env=args.api_key_env,
        api_key=api_key,
        no_auth=args.no_auth,
        reasoning_effort=args.reasoning_effort,
        reasoning_style=args.reasoning_style,
        timeout_secs=args.timeout_secs,
        temperature=args.temperature,
        max_tokens=args.max_tokens,
        max_tool_rounds=args.max_tool_rounds,
        trace_dir=args.trace_dir,
        rust_engine=args.rust_engine,
        rust_db_dir=args.rust_db_dir,
        fixed_now_ms=clock_now_ms,
        tz_offset_secs=clock_tz,
        clock_source=clock_source,
    )
    seeds = load_seed_ir(Path(args.seeds_dir))
    if not seeds:
        print(f"error: no seed island JSON files found in {args.seeds_dir}", file=sys.stderr)
        return 2

    print(
        f"Holm Golden Agent Eval: {len(cases)} case(s) | protocol={config.protocol} | "
        f"endpoint={config.redacted_endpoint()} | model={config.model} | "
        f"reasoning_effort={config.reasoning_effort} reasoning_style={config.reasoning_style}"
    )
    results: List[Dict[str, Any]] = []
    suite_started = time.perf_counter()
    for case in cases:
        result = run_case(case, config, seeds)
        results.append(result)
        status = result.get("status", "FAIL")
        print(
            f"[{status}] {result.get('id')} {result.get('title')} "
            f"(turns={result.get('tool_turns', 0)}, {result.get('latency_ms', 0)}ms)"
        )
        if not result.get("passed"):
            for failure in result.get("failures") or []:
                print(f"    - {failure}")
            if result.get("final_outcome_pass"):
                print(
                    f"    ~ accepted under {ACCEPTANCE_CRITERIA_VERSION}: "
                    "efficiency/recovery reclassification (strict verdict unchanged)"
                )
    total_ms = int((time.perf_counter() - suite_started) * 1000)
    passed = sum(1 for r in results if r.get("passed"))
    failed = len(results) - passed
    final_passed = sum(1 for r in results if r.get("final_outcome_pass"))

    if args.out_dir:
        out_dir = Path(args.out_dir)
    else:
        stamp = datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
        out_dir = ROOT_DIR / "tests" / "agent-eval" / "reports" / stamp
    json_path, md_path = write_reports(out_dir, doc, config, results, total_ms)
    print(f"Summary: {passed}/{len(results)} passed, {failed} failed in {total_ms} ms")
    print(
        f"Final outcome ({ACCEPTANCE_CRITERIA_VERSION}): {final_passed}/{len(results)} accepted "
        "(strict gate and exit code unchanged)"
    )
    print(f"JSON report: {json_path}")
    print(f"Markdown report: {md_path}")
    return 0 if failed == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
