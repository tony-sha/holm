//! Local zero-network interactive showcase for `holm demo`.

use std::io::{self, Write};

use serde_json::{json, Value};

use crate::error::CliError;
use crate::tools::{
    tool_request_human_decision_with_wait, PanelWaitResult, RequestHumanDecisionArgs, ToolConfig,
    MAX_PANEL_TIMEOUT_SECS, MIN_PANEL_TIMEOUT_SECS, PANEL_POLL_INTERVAL_MS,
};

pub const DEFAULT_DEMO_TIMEOUT_SECS: u64 = 120;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DemoArgs {
    pub timeout_sec: u64,
    pub dry_run: bool,
}

impl Default for DemoArgs {
    fn default() -> Self {
        Self {
            timeout_sec: DEFAULT_DEMO_TIMEOUT_SECS,
            dry_run: false,
        }
    }
}

/// Builds the canonical zero-network showcase request for `request_human_decision`.
pub fn build_demo_panel_json(timeout_sec: u64) -> Value {
    json!({
        "kind": "decision",
        "preset": "compare_options",
        "title": "Choose a Shell Accent Palette",
        "summary": "Preview Holm's native decision panel with swatches, topology, and timing spans. Select an option or type your own idea.",
        "allow_comment": true,
        "timeout_sec": timeout_sec,
        "sections": [
            {
                "id": "palette_choice",
                "title": "Visual Theme Options",
                "kind": "choice_cards",
                "choice_cards": {
                    "selection_mode": "single",
                    "allow_custom": true,
                    "custom_label": "Other / My own idea",
                    "custom_placeholder": "Describe a custom palette or hex tokens...",
                    "options": [
                        {
                            "id": "nordic_pine",
                            "title": "Nordic Pine",
                            "badge": "Balanced",
                            "recommended": true,
                            "default_selected": true,
                            "risk": "low",
                            "reversible": true,
                            "summary": "Warm porcelain canvas anchored by deep pine green for calm long reviews.",
                            "swatches": ["#F7F5F0", "#1F4E46", "#2D6A5E", "#D9E4DF"],
                            "pros": ["High AA contrast in light & dark mode", "Matches Holm's calm desk palette"],
                            "cons": ["Subtle warmth may feel softer than neon themes"],
                            "metrics": [
                                { "label": "Contrast", "value": "8.9:1", "tone": "positive" },
                                { "label": "Delta E", "value": "0.8", "tone": "positive" }
                            ]
                        },
                        {
                            "id": "slate_mono",
                            "title": "Slate Mono",
                            "badge": "Minimal",
                            "risk": "low",
                            "reversible": true,
                            "summary": "Cool neutral graphite inspired by e-ink readers and technical spec sheets.",
                            "swatches": ["#F4F6F8", "#334155", "#64748B"],
                            "pros": ["Zero visual distraction around code diffs", "Pairs cleanly with syntax colors"],
                            "cons": ["Lower emotional warmth for product demos"],
                            "metrics": [
                                { "label": "Contrast", "value": "10.2:1", "tone": "positive" },
                                { "label": "Chroma", "value": "0.02", "tone": "neutral" }
                            ]
                        },
                        {
                            "id": "amber_atelier",
                            "title": "Amber Atelier",
                            "badge": "Expressive",
                            "risk": "medium",
                            "reversible": true,
                            "summary": "Sunlit terracotta accent designed for editorial critiques and creative QA.",
                            "swatches": ["#FBF8F3", "#9A4A2E", "#D97706"],
                            "pros": ["Unmistakable call-to-action focus", "Warm photographic framing"],
                            "cons": ["Check badge contrast beside warning pills"],
                            "metrics": [
                                { "label": "Contrast", "value": "6.1:1", "tone": "warning" },
                                { "label": "Warmth", "value": "High", "tone": "neutral" }
                            ]
                        }
                    ]
                }
            },
            {
                "id": "rollout_topology",
                "title": "Local MCP Feedback Path",
                "kind": "node_graph",
                "node_graph": {
                    "layout": "dag",
                    "direction": "lr",
                    "selectable": true,
                    "nodes": [
                        { "id": "agent", "label": "Coding Agent", "subtitle": "holm demo / MCP", "status": "healthy", "badges": ["stdio"] },
                        { "id": "sqlite", "label": "Local SQLite", "subtitle": "mcp_panel_requests", "status": "active", "badges": ["local-only"] },
                        { "id": "panel", "label": "Holm.app", "subtitle": "SwiftUI panel", "status": "healthy", "badges": ["zero-net"] }
                    ],
                    "edges": [
                        { "from": "agent", "to": "sqlite", "label": "enqueue", "style": "solid" },
                        { "from": "sqlite", "to": "panel", "label": "poll", "style": "dashed" }
                    ]
                }
            },
            {
                "id": "render_trace",
                "title": "Panel Readiness Trace",
                "kind": "interval_track",
                "interval_track": {
                    "mode": "waterfall",
                    "total_ms": 420,
                    "unit_label": "ms",
                    "intervals": [
                        { "id": "total", "label": "Total Roundtrip", "start_ms": 0, "duration_ms": 420, "status": "ok", "metric_badge": "420ms" },
                        { "id": "validate", "parent_id": "total", "label": "Validate & Persist", "start_ms": 0, "duration_ms": 95, "status": "ok", "metric_badge": "95ms" },
                        { "id": "render", "parent_id": "total", "label": "SwiftUI Panel Mount", "start_ms": 110, "duration_ms": 280, "status": "running", "metric_badge": "280ms" }
                    ]
                }
            }
        ]
    })
}

/// Executes `holm demo` in either `--dry-run` (zero DB writes) or live local wait mode.
pub fn run_demo(config: &ToolConfig, args: &DemoArgs) -> Result<Value, CliError> {
    if !(MIN_PANEL_TIMEOUT_SECS..=MAX_PANEL_TIMEOUT_SECS).contains(&args.timeout_sec) {
        return Err(CliError::invalid_params(format!(
            "--timeout-sec must be between {MIN_PANEL_TIMEOUT_SECS} and {MAX_PANEL_TIMEOUT_SECS}"
        )));
    }

    let payload = build_demo_panel_json(args.timeout_sec);
    if args.dry_run {
        return Ok(payload);
    }

    let mut demo_cfg = config.clone();
    demo_cfg.allow_ui = true;
    if demo_cfg.client_name == crate::tools::DEFAULT_CLIENT_NAME {
        demo_cfg.client_name = "holm-demo".to_string();
    }

    let parsed = RequestHumanDecisionArgs::from_json(&payload)?;
    let _ = writeln!(
        io::stderr(),
        "Waiting for Holm.app to show the demo decision panel..."
    );
    match tool_request_human_decision_with_wait(
        &demo_cfg,
        parsed,
        None,
        PANEL_POLL_INTERVAL_MS,
        None,
    )? {
        PanelWaitResult::Response(value) => Ok(value),
        PanelWaitResult::Eof => Err(CliError::internal("Unexpected stdin EOF")),
    }
}
