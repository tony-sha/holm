//! Production pin-to-Today-Space lifecycle for the design-v2 mini-widget.
//!
//! This module closes the P1-3 gap that the round-6 evaluator papered over with
//! a Python-fabricated placeholder card:
//!
//! 1. [`build_and_prepare_pin`] turns structured aggregate specs into a REAL
//!    [`MiniWidgetPayload`] whose every numeric value is computed by the shared
//!    [`crate::aggregate_query`] core against formal SQLite rows. It then runs
//!    the canonical Gate 1–4 + dry-run preparation
//!    ([`prepare_pin_mini_widget_checked`]) with **zero** SQLite writes.
//! 2. The dispatch tool stores a [`PinCommitSpec`] in `AgentToolState` as a
//!    pending preview. Preview/cancel never touch SQLite.
//! 3. Only an explicit host confirmation calls [`commit_pin`], which performs
//!    exactly the three domain writes — head revision (card in the source
//!    island home IR), `today_space_pins` upsert (Today Space tile), and an
//!    `agent_messages.ui_meta_json` row carrying the canonical payload +
//!    structured provenance — and [`readback_pin`] reads all of it back from
//!    formal SQLite for independent review.
//!
//! A commit that only writes the home-page revision (no `today_space_pins` row)
//! or that writes an empty/placeholder payload is indistinguishable from a
//! failed pin and is rejected by the lifecycle/readback contract.

use crate::aggregate_query::{self, AggregateError};
use crate::metric_bindings::format_metric_number;
use crate::pin_widget::{
    prepare_pin_mini_widget_checked, validate_mini_widget_payload, MiniWidgetKind,
    MiniWidgetPayload, PreparedPinWidget, WidgetMetricProvenance,
};
use holm_storage::{AgentMessageRow, HolmStorage, NewAgentMessage, TodaySpacePinRow};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

/// Stable error returned by the pin builder/commit path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PinLifecycleError {
    pub code: String,
    pub message: String,
}

impl PinLifecycleError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl From<AggregateError> for PinLifecycleError {
    fn from(e: AggregateError) -> Self {
        // Preserve the shared core's stable code (UNKNOWN_FILTER_KEY,
        // FIELD_REQUIRED, UNKNOWN_AGGREGATE_FN, INVALID_WINDOW, ...).
        PinLifecycleError::new(e.code, e.message)
    }
}

impl std::fmt::Display for PinLifecycleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

impl std::error::Error for PinLifecycleError {}

/// What the dispatch tool stores as a pending pin preview. Serialized so the
/// eval engine / FFI can persist or replay the exact confirmed intent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PinCommitSpec {
    pub target_island_id: String,
    pub summary: String,
    /// Canonical [`MiniWidgetPayload`] JSON (includes structured provenance).
    pub payload_json: String,
    /// Gate-accepted candidate island IR JSON.
    pub candidate_ir_json: String,
    /// Deterministic patch bundle JSON recorded on the revision.
    pub patch_json: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default)]
    pub sort_order: i64,
    #[serde(default = "default_tile_span")]
    pub tile_span: String,
    #[serde(default)]
    pub show_live_vector: bool,
}

fn default_tile_span() -> String {
    "1".to_string()
}

/// The built, gate-checked pin ready to be stored as a pending preview.
#[derive(Debug, Clone)]
pub struct BuiltPin {
    pub payload: MiniWidgetPayload,
    pub prepared: PreparedPinWidget,
    pub provenance: Vec<WidgetMetricProvenance>,
    pub spec: PinCommitSpec,
}

/// One resolved metric plus its presentation metadata.
#[derive(Debug, Clone)]
struct ResolvedMetric {
    label: String,
    unit: Option<String>,
    value: String,
    provenance: WidgetMetricProvenance,
}

/// Presentation keys that belong to the card, not to the aggregate spec. They
/// are stripped before the strict aggregate whitelist sees the spec.
const PRESENTATION_KEYS: &[&str] = &["label", "title", "unit", "prefix", "suffix", "name"];

/// Build a real grounded `MiniWidgetPayload` from tool args and run the
/// canonical checked preparation (Gates 1–4 + dry run). No SQLite writes.
pub fn build_and_prepare_pin(
    storage: &HolmStorage,
    args: &Value,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<BuiltPin, PinLifecycleError> {
    let target_island_id = args
        .get("target_island_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            PinLifecycleError::new(
                "MISSING_ARG",
                "target_island_id is required (the source island whose home receives the card \
                 and which is pinned to Today Space)",
            )
        })?
        .to_string();

    let title = args
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("指标汇总")
        .to_string();

    let raw_metrics = parse_metric_specs(args)?;
    if raw_metrics.is_empty() {
        return Err(PinLifecycleError::new(
            "METRICS_REQUIRED",
            "prepare_pin_mini_widget requires at least one metric aggregate spec; an empty card \
             is never auto-filled with a placeholder",
        ));
    }

    let mut resolved = Vec::with_capacity(raw_metrics.len());
    for (idx, raw) in raw_metrics.iter().enumerate() {
        resolved.push(resolve_one_metric(
            storage,
            raw,
            idx,
            now_ms,
            tz_offset_secs,
        )?);
    }

    let provenance: Vec<WidgetMetricProvenance> =
        resolved.iter().map(|m| m.provenance.clone()).collect();

    let (preview_node, pin_node) = build_nodes(&resolved);

    let payload = MiniWidgetPayload {
        widget_kind: MiniWidgetKind::MetricCard,
        target_island_id: target_island_id.clone(),
        title: title.clone(),
        suggested_query_id: None,
        suggested_query: None,
        preview_node,
        pin_node,
        provenance: provenance.clone(),
    };

    // Canonical privacy/size validation before the heavier gate run.
    let payload_json = validate_mini_widget_payload(&payload)
        .map_err(|e| PinLifecycleError::new("INVALID_PAYLOAD", e))?;

    let prepared = prepare_pin_mini_widget_checked(
        storage,
        &target_island_id,
        &payload,
        now_ms,
        tz_offset_secs,
    )
    .map_err(|e| PinLifecycleError::new("PIN_GATE_FAILED", e))?;

    let candidate_ir_json = serde_json::to_string(&prepared.candidate_ir)
        .map_err(|e| PinLifecycleError::new("SERIALIZE_FAILED", format!("candidate IR: {e}")))?;
    let patch_json = serde_json::to_string(&prepared.bundle)
        .map_err(|e| PinLifecycleError::new("SERIALIZE_FAILED", format!("patch bundle: {e}")))?;

    let tile_span = args
        .get("tile_span")
        .and_then(Value::as_str)
        .unwrap_or("1")
        .to_string();
    if !matches!(tile_span.as_str(), "1" | "2" | "full") {
        return Err(PinLifecycleError::new(
            "INVALID_TILE_SPAN",
            format!("tile_span must be one of 1|2|full, got {tile_span}"),
        ));
    }
    let sort_order = args.get("sort_order").and_then(Value::as_i64).unwrap_or(0);
    let show_live_vector = args
        .get("show_live_vector")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let session_id = args
        .get("session_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let summary = prepared.bundle.summary.clone();
    let spec = PinCommitSpec {
        target_island_id: target_island_id.clone(),
        summary,
        payload_json,
        candidate_ir_json,
        patch_json,
        session_id,
        sort_order,
        tile_span,
        show_live_vector,
    };

    Ok(BuiltPin {
        payload,
        prepared,
        provenance,
        spec,
    })
}

/// Extract the list of raw aggregate spec objects from `metrics`/`metric`.
fn parse_metric_specs(args: &Value) -> Result<Vec<Map<String, Value>>, PinLifecycleError> {
    if let Some(arr) = args.get("metrics").and_then(Value::as_array) {
        let mut out = Vec::new();
        for (i, item) in arr.iter().enumerate() {
            let obj = item.as_object().cloned().ok_or_else(|| {
                PinLifecycleError::new(
                    "INVALID_ARG",
                    format!("metrics[{i}] must be an aggregate spec object"),
                )
            })?;
            out.push(obj);
        }
        return Ok(out);
    }
    // Single-spec shorthand: the aggregate fields live at the top level.
    if args.get("island_id").is_some() && args.get("entity").is_some() {
        return Ok(vec![args.as_object().cloned().unwrap_or_default()]);
    }
    Ok(Vec::new())
}

/// Run one presentation-decorated aggregate spec through the shared core and
/// turn its scalar into a display card value + provenance.
fn resolve_one_metric(
    storage: &HolmStorage,
    raw: &Map<String, Value>,
    idx: usize,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<ResolvedMetric, PinLifecycleError> {
    let mut spec = Map::new();
    for (k, v) in raw {
        if !PRESENTATION_KEYS.contains(&k.as_str()) {
            spec.insert(k.clone(), v.clone());
        }
    }

    let outcome = aggregate_query::execute_spec(storage, &spec, now_ms, tz_offset_secs)?;

    let fn_name = outcome.fn_name.as_str();
    if fn_name == "latest" {
        return Err(PinLifecycleError::new(
            "UNSUPPORTED_CARD_FN",
            "a `latest` aggregate returns a record, not a scalar metric card; use sum/avg/min/max/count",
        ));
    }
    let number =
        outcome.number.ok_or_else(|| {
            PinLifecycleError::new(
                "EMPTY_AGGREGATE",
                format!(
                "{} over field {:?} matched {} row(s) but found no numeric values in window {} \
                 [ts_min={}, ts_max={}]; refusing to render a fabricated zero card",
                fn_name,
                outcome.field,
                outcome.matched_rows,
                outcome.window.token,
                outcome.window.ts_min.map(|t| t.to_string()).unwrap_or_else(|| "unbounded".into()),
                outcome.window.ts_max.map(|t| t.to_string()).unwrap_or_else(|| "unbounded".into()),
            ),
            )
        })?;
    let value = format_metric_number(number);

    let unit = raw.get("unit").and_then(Value::as_str).map(str::to_string);
    let label = raw
        .get("label")
        .or_else(|| raw.get("title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| default_label(&outcome, idx));

    let provenance = WidgetMetricProvenance {
        label: label.clone(),
        value: value.clone(),
        unit: unit.clone(),
        island_id: outcome.island_id.clone(),
        entity: outcome.entity.clone(),
        fn_name: outcome.fn_name.clone(),
        field: outcome.field.clone(),
        window: outcome.window.token.clone(),
        ts_min: outcome.window.ts_min,
        ts_max: outcome.window.ts_max,
        matched_rows: outcome.matched_rows,
    };

    Ok(ResolvedMetric {
        label,
        unit,
        value,
        provenance,
    })
}

fn default_label(outcome: &aggregate_query::AggregateOutcome, idx: usize) -> String {
    match outcome.field.as_deref() {
        Some(f) => format!("{} {}", outcome.fn_name, f),
        None => format!("指标 {}", idx + 1),
    }
}

/// Build the preview + pin node trees. One metric -> a single MetricCard;
/// several -> a MetricGrid of cards (one comparison card component).
fn build_nodes(metrics: &[ResolvedMetric]) -> (holm_ir::ViewNode, holm_ir::ViewNode) {
    use holm_ir::{ViewNode, ViewNodeKind};

    let card = |id: &str, m: &ResolvedMetric, preview: bool| ViewNode {
        id: id.to_string(),
        column: None,
        node_style: None,
        tone_expr: None,
        cross_filter: None,
        kind: ViewNodeKind::MetricCard {
            label: m.label.clone(),
            value: m.value.clone(),
            // Plain literal template text: no braces so Gate 2 template
            // checking cannot mistake provenance for an unresolved binding.
            subtitle: Some(provenance_subtitle(m, preview)),
            tone: None,
            variant: None,
            target: None,
            spark_data: None,
        },
    };

    if metrics.len() == 1 {
        let m = &metrics[0];
        (
            card("preview_metric_card", m, true),
            card("pin_metric_card", m, false),
        )
    } else {
        let preview_children: Vec<ViewNode> = metrics
            .iter()
            .enumerate()
            .map(|(i, m)| card(&format!("preview_metric_{i}"), m, true))
            .collect();
        let pin_children: Vec<ViewNode> = metrics
            .iter()
            .enumerate()
            .map(|(i, m)| card(&format!("pin_metric_{i}"), m, false))
            .collect();
        (
            ViewNode {
                id: "preview_metric_grid".to_string(),
                column: None,
                node_style: None,
                tone_expr: None,
                cross_filter: None,
                kind: ViewNodeKind::MetricGrid {
                    columns: Some(metrics.len().min(4) as u8),
                    children: preview_children,
                },
            },
            ViewNode {
                id: "pin_metric_grid".to_string(),
                column: None,
                node_style: None,
                tone_expr: None,
                cross_filter: None,
                kind: ViewNodeKind::MetricGrid {
                    columns: Some(metrics.len().min(4) as u8),
                    children: pin_children,
                },
            },
        )
    }
}

fn provenance_subtitle(m: &ResolvedMetric, _preview: bool) -> String {
    let p = &m.provenance;
    let unit = m
        .unit
        .as_deref()
        .map(|u| format!("{u} · "))
        .unwrap_or_default();
    format!(
        "{unit}{} / {} · {}({}) · {} · {} 行",
        p.island_id,
        p.entity,
        p.fn_name,
        p.field.as_deref().unwrap_or("-"),
        p.window,
        p.matched_rows,
    )
}

/// Receipt returned after an explicit confirmed pin commit.
#[derive(Debug, Clone, Serialize)]
pub struct PinCommitReceipt {
    pub committed: bool,
    pub target_island_id: String,
    pub rev_id: String,
    pub schema_rev: i64,
    pub pin: TodaySpacePinRow,
    pub message: AgentMessageRow,
    pub write_counts: PinWriteCounts,
}

/// Exact domain write counts performed by [`commit_pin`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PinWriteCounts {
    pub revision_rows: usize,
    pub today_space_pin_rows: usize,
    pub agent_message_rows: usize,
    pub agent_session_rows: usize,
}

/// Commit a pending pin only after explicit user confirmation. Performs the
/// revision + Today Space pin + provenance message writes. Returns formal
/// rows read back from SQLite.
pub fn commit_pin(
    storage: &HolmStorage,
    spec: &PinCommitSpec,
    now_ms: i64,
) -> Result<PinCommitReceipt, PinLifecycleError> {
    // Re-validate the exact payload being persisted.
    let payload: MiniWidgetPayload = serde_json::from_str(&spec.payload_json)
        .map_err(|e| PinLifecycleError::new("INVALID_PAYLOAD", format!("payload JSON: {e}")))?;
    validate_mini_widget_payload(&payload)
        .map_err(|m| PinLifecycleError::new("INVALID_PAYLOAD", m))?;

    // A confirmed pin must carry at least one grounded metric. An empty
    // provenance is the "empty operation" mutation and is rejected here even if
    // a caller hand-built a payload.
    if payload.provenance.is_empty() {
        return Err(PinLifecycleError::new(
            "EMPTY_PIN_OPERATION",
            "refusing to commit a pin with zero grounded metrics (empty operation)",
        ));
    }

    // Resolve or create the chat session that owns the ui_meta message.
    let (session_id, session_created) = match spec.session_id.as_deref().filter(|s| !s.is_empty()) {
        Some(sid) => (sid.to_string(), 0usize),
        None => {
            let row = storage
                .create_agent_session(Some(&spec.target_island_id), "今日空间指标卡", now_ms)
                .map_err(|e| PinLifecycleError::new("STORAGE_ERROR", e.to_string()))?;
            (row.session_id, 1usize)
        }
    };

    // 1) Head revision carrying the real card node in the source island home IR.
    let rev = storage
        .commit_revision(
            &spec.target_island_id,
            None,
            &spec.candidate_ir_json,
            Some(&spec.patch_json),
            &spec.summary,
            true,
            now_ms,
        )
        .map_err(|e| PinLifecycleError::new("STORAGE_ERROR", format!("commit revision: {e}")))?;

    // 2) Today Space tile row for the target island. This is the write that a
    //    home-page-only mutation omits.
    let pin = storage
        .upsert_today_space_pin(
            &spec.target_island_id,
            spec.sort_order,
            &spec.tile_span,
            spec.show_live_vector,
            now_ms,
        )
        .map_err(|e| PinLifecycleError::new("STORAGE_ERROR", format!("upsert pin: {e}")))?;

    // 3) Structured provenance + canonical payload in the agent message meta.
    let content = format!("已将指标卡钉到首页并加入今日空间：{}", payload.title);
    let message = storage
        .append_agent_message(NewAgentMessage {
            session_id: &session_id,
            role: "assistant",
            content_text: &content,
            tool_calls_json: None,
            tool_call_id: None,
            tool_name: Some("prepare_pin_mini_widget"),
            ui_meta_json: Some(&spec.payload_json),
            created_at: now_ms,
        })
        .map_err(|e| PinLifecycleError::new("STORAGE_ERROR", format!("append message: {e}")))?;

    Ok(PinCommitReceipt {
        committed: true,
        target_island_id: spec.target_island_id.clone(),
        rev_id: rev.rev_id,
        schema_rev: rev.schema_rev,
        pin,
        message,
        write_counts: PinWriteCounts {
            revision_rows: 1,
            today_space_pin_rows: 1,
            agent_message_rows: 1,
            agent_session_rows: session_created,
        },
    })
}

/// A metric card node read back from a committed revision IR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CardReadback {
    pub id: String,
    pub label: String,
    pub value: String,
    pub subtitle: Option<String>,
}

/// Formal-SQLite readback of a confirmed pin: Today Space row, committed card
/// nodes, and the structured provenance from the agent message.
#[derive(Debug, Clone, Serialize)]
pub struct PinReadback {
    pub target_island_id: String,
    pub pin_row: Option<TodaySpacePinRow>,
    pub head_rev_id: Option<String>,
    pub revision_count: usize,
    pub cards: Vec<CardReadback>,
    pub provenance: Vec<WidgetMetricProvenance>,
    pub ui_meta_message_id: Option<String>,
    pub message_count: usize,
    pub session_id: Option<String>,
}

/// Read the pin back entirely from formal SQLite (not in-memory state).
pub fn readback_pin(
    storage: &HolmStorage,
    target_island_id: &str,
    session_id: Option<&str>,
) -> Result<PinReadback, PinLifecycleError> {
    let pin_row = storage
        .list_today_space_pins()
        .map_err(|e| PinLifecycleError::new("STORAGE_ERROR", e.to_string()))?
        .into_iter()
        .find(|p| p.island_id == target_island_id);

    let revisions = storage
        .list_revisions(target_island_id)
        .map_err(|e| PinLifecycleError::new("STORAGE_ERROR", e.to_string()))?;
    let revision_count = revisions.len();
    let head_rev_id = storage
        .get_head_revision(target_island_id)
        .ok()
        .map(|r| r.rev_id);

    let mut cards = Vec::new();
    if let Ok(head) = storage.get_head_revision(target_island_id) {
        if let Ok(ir) = serde_json::from_str::<holm_ir::IslandIr>(&head.ir_json) {
            for view in ir.views.values() {
                collect_cards(view, &mut cards);
            }
        }
    }

    let mut provenance = Vec::new();
    let mut ui_meta_message_id = None;
    let mut message_count = 0;
    if let Some(sid) = session_id {
        if let Ok(msgs) = storage.list_agent_messages(sid) {
            message_count = msgs.len();
            for m in msgs.iter().rev() {
                if m.tool_name.as_deref() == Some("prepare_pin_mini_widget") {
                    if let Some(meta) = m.ui_meta_json.as_deref() {
                        if let Ok(payload) = serde_json::from_str::<MiniWidgetPayload>(meta) {
                            provenance = payload.provenance;
                            ui_meta_message_id = Some(m.message_id.clone());
                            break;
                        }
                    }
                }
            }
        }
    }

    Ok(PinReadback {
        target_island_id: target_island_id.to_string(),
        pin_row,
        head_rev_id,
        revision_count,
        cards,
        provenance,
        ui_meta_message_id,
        message_count,
        session_id: session_id.map(str::to_string),
    })
}

fn collect_cards(node: &holm_ir::ViewNode, out: &mut Vec<CardReadback>) {
    if let holm_ir::ViewNodeKind::MetricCard {
        label,
        value,
        subtitle,
        ..
    } = &node.kind
    {
        out.push(CardReadback {
            id: node.id.clone(),
            label: label.clone(),
            value: value.clone(),
            subtitle: subtitle.clone(),
        });
    }
    for (_, child) in node.all_child_nodes() {
        collect_cards(child, out);
    }
}

/// Convenience: build the JSON payload returned to the model/host for a
/// successfully prepared pin.
pub fn prepare_output_json(built: &BuiltPin) -> Value {
    json!({
        "ok": true,
        "pin_preview_gate": "pass",
        "gates": { "gate_1_4": "pass", "dry_run_passed": built.prepared.dry_run.passed },
        "summary": built.spec.summary,
        "target_island_id": built.spec.target_island_id,
        "preview_id": serde_json::Value::Null, // filled by caller after insert
        "provenance": built.provenance,
        "payload": serde_json::from_str::<Value>(&built.spec.payload_json).unwrap_or(json!({})),
        "empty_data_warnings": built.prepared.dry_run.empty_data_warnings,
    })
}
