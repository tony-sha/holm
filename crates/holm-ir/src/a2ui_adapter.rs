//! Pure, deterministic, zero-network A2UI (v0.8 / v0.9 / v1.0) subset adapter for Holm.
//!
//! Lowers untrusted declarative A2UI JSON surfaces into either:
//! - Target A: [`CanonicalPanelSpec`] for ephemeral bidirectional `request_human_decision` panels.
//! - Target B: [`A2uiIslandLowering`] producing a canonical `Holm IR v1.0` [`IslandIr`] strictly
//!   within the 38 frozen [`ViewNodeKind`] variants (zero new primitives, zero arbitrary HTML/JS).

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::ir::{
    ActionBinding, ActionDef, ActionStep, ArtifactCanvasItem, ArtifactCheckItem, ButtonStyle,
    EntitySpec, FieldInputRole, FieldInputStyle, FieldSpec, FieldType, FormMode, FormPresentation,
    FrameTabSpec, IndexSlot, IntervalTrackEntry, IslandIr, IslandMeta, LayoutFrameKind,
    LogStreamStaticEntry, MetricCardVariant, NodeGraphEdge, NodeGraphNode, PageArchetype,
    QuerySpec, RecordRowVariant, SchemaSpec, SectionVariant, StateFieldSpec, TextStyle, Tone,
    ViewNode, ViewNodeKind, IR_VERSION_V1_0, IR_VERSION_V1_1, IR_VERSION_V1_2,
};
use crate::value::HolmValue;

/// Maximum number of components permitted in a single A2UI surface (DoS guard).
pub const MAX_A2UI_COMPONENTS: usize = 128;

/// Maximum component graph nesting depth permitted (strictly below Gate 4 `MAX_UI_TREE_DEPTH = 12`).
pub const MAX_A2UI_DEPTH: usize = 10;

/// Maximum Unicode scalar values permitted in any single string inside an A2UI payload.
pub const MAX_A2UI_STRING_CHARS: usize = 4096;

/// Canonical panel schema version persisted to `mcp_panel_requests.payload_json`.
pub const CANONICAL_PANEL_SCHEMA_VERSION: u32 = 1;

const ACCENT_WHITELIST: &[&str] = &[
    "pine", "slate", "amber", "emerald", "indigo", "blue", "teal", "cyan", "mint", "green",
    "yellow", "orange", "red", "pink", "purple", "brown", "gray", "neutral",
];

const ICON_WHITELIST: &[&str] = &[
    "plus",
    "plus.circle",
    "plus.circle.fill",
    "minus",
    "minus.circle",
    "trash",
    "trash.fill",
    "pencil",
    "square.and.pencil",
    "checkmark",
    "checkmark.circle",
    "checkmark.circle.fill",
    "xmark",
    "xmark.circle",
    "chevron.left",
    "chevron.right",
    "chevron.up",
    "chevron.down",
    "magnifyingglass",
    "star",
    "star.fill",
    "seal",
    "seal.fill",
    "heart",
    "heart.fill",
    "flame",
    "flame.fill",
    "bolt",
    "bolt.fill",
    "calendar",
    "clock",
    "clock.fill",
    "tray",
    "tray.fill",
    "folder",
    "folder.fill",
    "doc",
    "doc.text",
    "list.bullet",
    "chart.bar",
    "chart.bar.fill",
    "chart.pie",
    "chart.pie.fill",
    "chart.line.uptrend.xyaxis",
    "cup.and.saucer",
    "cup.and.saucer.fill",
    "mug",
    "mug.fill",
    "takeoutbag.and.cup.and.straw",
    "takeoutbag.and.cup.and.straw.fill",
    "yensign.circle",
    "yensign.circle.fill",
    "dollarsign.circle",
    "dollarsign.circle.fill",
    "creditcard",
    "creditcard.fill",
    "cart",
    "cart.fill",
    "bag",
    "bag.fill",
    "figure.run",
    "figure.walk",
    "figure.mind.and.body",
    "airplane",
    "airplane.fill",
    "dumbbell",
    "dumbbell.fill",
    "bed.double",
    "bed.double.fill",
    "moon",
    "moon.fill",
    "sun.max",
    "sun.max.fill",
    "drop",
    "drop.fill",
    "leaf",
    "leaf.fill",
    "pills",
    "pills.fill",
    "book",
    "book.fill",
    "bookmark",
    "bookmark.fill",
    "tag",
    "tag.fill",
    "bell",
    "bell.fill",
    "gear",
    "gearshape",
    "gearshape.fill",
    "person",
    "person.fill",
    "house",
    "house.fill",
    "map",
    "map.fill",
    "island",
    "sparkles",
    "wand.and.stars",
    "arrow.uturn.backward",
    "arrow.clockwise",
    "slider.horizontal.3",
    "note.text",
];

/// Structured error returned by the deterministic A2UI adapter.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum A2uiError {
    #[error("invalid A2UI payload: {0}")]
    InvalidInput(String),

    #[error("invalid island_id: {0}")]
    InvalidIslandId(String),

    #[error("A2UI surface has {count} components, exceeding limit of {max}")]
    TooManyComponents { count: usize, max: usize },

    #[error("A2UI component graph depth {depth} exceeds maximum allowed depth of {max}")]
    MaxDepthExceeded { depth: usize, max: usize },

    #[error("A2UI component graph contains a cycle involving '{node_id}'")]
    CycleDetected { node_id: String },

    #[error("A2UI string length {len} exceeds maximum allowed length of {max} characters")]
    StringTooLong { len: usize, max: usize },

    #[error("unsafe URL scheme rejected in A2UI payload: {0}")]
    UnsafeUrl(String),
}

impl A2uiError {
    /// Stable machine-readable error code for MCP / CLI responses.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidInput(_) | Self::InvalidIslandId(_) => "INVALID_PARAMS",
            Self::TooManyComponents { .. } => "A2UI_TOO_MANY_COMPONENTS",
            Self::MaxDepthExceeded { .. } => "A2UI_MAX_DEPTH_EXCEEDED",
            Self::CycleDetected { .. } => "A2UI_CYCLE_DETECTED",
            Self::StringTooLong { .. } => "A2UI_STRING_TOO_LONG",
            Self::UnsafeUrl(_) => "A2UI_UNSAFE_URL",
        }
    }
}

/// Canonical structured section item for native MCP decision panels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelSectionItem {
    pub label: String,
    pub value: String,
    pub tone: String,
}

/// Optional structured code diff payload inside a [`PanelSection`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelCodeDiffSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_text: Option<String>,
}

/// Optional structured log stream payload inside a [`PanelSection`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelLogStreamSpec {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<LogStreamStaticEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_log: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_collapsed: Option<bool>,
}

/// Optional structured JSON tree payload inside a [`PanelSection`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelJsonTreeSpec {
    pub json_text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_expand_depth: Option<u32>,
}

/// Optional structured visual artifact canvas payload inside a [`PanelSection`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelArtifactCanvasSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<ArtifactCanvasItem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<ArtifactCheckItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_pin_annotations: Option<bool>,
}

/// Optional structured node-edge topology payload inside a [`PanelSection`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelNodeGraphSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nodes: Vec<NodeGraphNode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<NodeGraphEdge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selectable: Option<bool>,
}

/// Optional structured hierarchical interval track payload inside a [`PanelSection`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelIntervalTrackSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_label: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub intervals: Vec<IntervalTrackEntry>,
}

/// Metric key-value delta entry on a [`PanelChoiceCardOption`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelChoiceCardMetric {
    pub label: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<String>,
}

/// Single option card inside a [`PanelChoiceCardsSpec`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelChoiceCardOption {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
    #[serde(default)]
    pub recommended: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reversible: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pros: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cons: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub metrics: Vec<PanelChoiceCardMetric>,
    #[serde(default)]
    pub default_selected: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub swatches: Vec<String>,
}

fn default_true() -> bool {
    true
}

/// Universal tradeoff / option comparison section inside a [`PanelSection`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelChoiceCardsSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<PanelChoiceCardOption>,
    #[serde(default = "default_true")]
    pub allow_custom: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_placeholder: Option<String>,
}

/// Canonical structured section card for native MCP decision panels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub items: Vec<PanelSectionItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_diff: Option<PanelCodeDiffSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_stream: Option<PanelLogStreamSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub json_tree: Option<PanelJsonTreeSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_canvas: Option<PanelArtifactCanvasSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_graph: Option<PanelNodeGraphSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_track: Option<PanelIntervalTrackSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice_cards: Option<PanelChoiceCardsSpec>,
}

/// Option entry for an enum field in a canonical native panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelFieldOption {
    pub value: String,
    pub label: String,
}

/// Interactive parameter field inside a canonical native panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PanelField {
    pub id: String,
    pub label: String,
    pub field_type: String,
    pub required: bool,
    pub default_value: Option<Value>,
    pub placeholder: Option<String>,
    pub options: Vec<PanelFieldOption>,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

/// Action button inside a canonical native panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelAction {
    pub id: String,
    pub label: String,
    pub style: String,
}

/// Canonical normalized panel payload persisted in `mcp_panel_requests.payload_json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanonicalPanelSpec {
    pub schema_version: u32,
    pub kind: String,
    pub title: String,
    pub summary: String,
    pub island_id: Option<String>,
    pub sections: Vec<PanelSection>,
    pub fields: Vec<PanelField>,
    pub actions: Vec<PanelAction>,
    pub allow_comment: bool,
    pub degraded_components: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
}

/// Options controlling Target B (`IslandIr` v1.0) lowering from an A2UI surface.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct A2uiIslandOptions {
    pub island_id: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub accent: Option<String>,
}

/// Result of lowering an A2UI surface into a canonical `IR v1.0` [`IslandIr`].
#[derive(Debug, Clone, PartialEq)]
pub struct A2uiIslandLowering {
    pub ir: IslandIr,
    pub degraded_components: Vec<String>,
    pub list_entity: Option<String>,
    pub initial_rows: Vec<BTreeMap<String, Value>>,
}

#[derive(Debug, Clone)]
struct ParsedComponent {
    id: String,
    kind: String,
    props: Map<String, Value>,
}

#[derive(Debug, Clone)]
struct ParsedSurface {
    surface_id: Option<String>,
    root_id: Option<String>,
    components: BTreeMap<String, ParsedComponent>,
    data_model: Map<String, Value>,
}

// -----------------------------------------------------------------------------
// Validation & Parsing Helpers
// -----------------------------------------------------------------------------

/// Deterministically slugifies a raw identifier into a valid Holm `island_id`
/// matching `^[a-z][a-z0-9_]{1,47}$`.
pub fn slugify_island_id(raw: &str) -> Result<String, A2uiError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(A2uiError::InvalidIslandId(
            "island_id or surfaceId must not be empty".to_string(),
        ));
    }

    let mut out = String::with_capacity(trimmed.len().min(48));
    let mut prev_underscore = false;
    for ch in trimmed.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_lowercase() || lower.is_ascii_digit() {
            out.push(lower);
            prev_underscore = false;
        } else if !prev_underscore && !out.is_empty() {
            out.push('_');
            prev_underscore = true;
        }
    }
    let cleaned = out.trim_matches('_').to_string();
    if cleaned.is_empty() {
        return Err(A2uiError::InvalidIslandId(format!(
            "cannot derive valid island_id from '{raw}'"
        )));
    }

    let mut slug = if cleaned
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_lowercase)
        && cleaned.len() >= 2
    {
        cleaned
    } else {
        format!("a2ui_{cleaned}")
    };

    if slug.len() > 48 {
        slug.truncate(48);
        while slug.ends_with('_') {
            slug.pop();
        }
    }
    if slug.len() < 2
        || !slug.as_bytes()[0].is_ascii_lowercase()
        || !slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err(A2uiError::InvalidIslandId(format!(
            "cannot derive valid island_id from '{raw}'"
        )));
    }
    Ok(slug)
}

fn sanitize_field_id(raw: &str, fallback_idx: usize) -> String {
    let mut out = String::new();
    let mut prev_underscore = false;
    for ch in raw.trim().chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_lowercase() || lower.is_ascii_digit() {
            out.push(lower);
            prev_underscore = false;
        } else if !prev_underscore && !out.is_empty() {
            out.push('_');
            prev_underscore = true;
        }
    }
    let cleaned = out.trim_matches('_').to_string();
    let mut id = if cleaned.is_empty() {
        format!("field_{fallback_idx}")
    } else if cleaned.as_bytes()[0].is_ascii_lowercase() && cleaned.len() >= 2 {
        cleaned
    } else {
        format!("f_{cleaned}")
    };
    if id.len() > 48 {
        id.truncate(48);
        while id.ends_with('_') {
            id.pop();
        }
    }
    if id.len() < 2 {
        id = format!("field_{fallback_idx}");
    }
    id
}

fn normalize_icon(raw: Option<&str>) -> String {
    if let Some(candidate) = raw.map(str::trim).filter(|s| !s.is_empty()) {
        if ICON_WHITELIST.contains(&candidate) {
            return candidate.to_string();
        }
    }
    "sparkles".to_string()
}

fn normalize_accent(raw: Option<&str>) -> String {
    if let Some(candidate) = raw.map(str::trim).filter(|s| !s.is_empty()) {
        let lower = candidate.to_ascii_lowercase();
        if ACCENT_WHITELIST.contains(&lower.as_str()) {
            return lower;
        }
    }
    "blue".to_string()
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        s.chars().take(max_chars).collect()
    }
}

fn scan_value_safety(value: &Value, depth: usize) -> Result<(), A2uiError> {
    if depth > 64 {
        return Err(A2uiError::MaxDepthExceeded {
            depth,
            max: MAX_A2UI_DEPTH,
        });
    }
    match value {
        Value::String(s) => {
            let char_len = s.chars().count();
            if char_len > MAX_A2UI_STRING_CHARS {
                return Err(A2uiError::StringTooLong {
                    len: char_len,
                    max: MAX_A2UI_STRING_CHARS,
                });
            }
            let trimmed_lower = s.trim_start().to_ascii_lowercase();
            if trimmed_lower.starts_with("javascript:") || trimmed_lower.starts_with("vbscript:") {
                return Err(A2uiError::UnsafeUrl(truncate_chars(s.trim(), 48)));
            }
        }
        Value::Array(arr) => {
            for item in arr {
                scan_value_safety(item, depth + 1)?;
            }
        }
        Value::Object(map) => {
            for (k, v) in map {
                let k_len = k.chars().count();
                if k_len > MAX_A2UI_STRING_CHARS {
                    return Err(A2uiError::StringTooLong {
                        len: k_len,
                        max: MAX_A2UI_STRING_CHARS,
                    });
                }
                scan_value_safety(v, depth + 1)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn parse_data_model_contents(entries: &[Value]) -> Map<String, Value> {
    let mut out = Map::new();
    for entry in entries {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let Some(key) = obj.get("key").and_then(Value::as_str) else {
            continue;
        };
        if let Some(v) = obj.get("valueString").and_then(Value::as_str) {
            out.insert(key.to_string(), Value::String(v.to_string()));
        } else if let Some(v) = obj.get("valueNumber") {
            out.insert(key.to_string(), v.clone());
        } else if let Some(v) = obj.get("valueBoolean").and_then(Value::as_bool) {
            out.insert(key.to_string(), Value::Bool(v));
        } else if let Some(arr) = obj.get("valueMap").and_then(Value::as_array) {
            out.insert(
                key.to_string(),
                Value::Object(parse_data_model_contents(arr)),
            );
        } else if let Some(v) = obj.get("valueArray") {
            out.insert(key.to_string(), v.clone());
        } else if let Some(v) = obj.get("value") {
            out.insert(key.to_string(), v.clone());
        }
    }
    out
}

fn merge_data_model(target: &mut Map<String, Value>, update: &Value) {
    let Some(obj) = update.as_object() else {
        return;
    };
    if let Some(contents) = obj.get("contents").and_then(Value::as_array) {
        let parsed = parse_data_model_contents(contents);
        if let Some(path) = obj
            .get("path")
            .and_then(Value::as_str)
            .map(|p| p.trim_matches('/'))
            .filter(|p| !p.is_empty())
        {
            target.insert(path.to_string(), Value::Object(parsed));
        } else {
            for (k, v) in parsed {
                target.insert(k, v);
            }
        }
        return;
    }
    if let Some(path) = obj
        .get("path")
        .and_then(Value::as_str)
        .map(|p| p.trim_matches('/'))
        .filter(|p| !p.is_empty())
    {
        if let Some(val) = obj.get("value") {
            target.insert(path.to_string(), val.clone());
            return;
        }
    }
    if let Some(data_obj) = obj.get("data").and_then(Value::as_object) {
        for (k, v) in data_obj {
            target.insert(k.clone(), v.clone());
        }
        return;
    }
    if let Some(val_obj) = obj.get("value").and_then(Value::as_object) {
        for (k, v) in val_obj {
            target.insert(k.clone(), v.clone());
        }
        return;
    }
    for (k, v) in obj {
        if k == "surfaceId" || k == "surface_id" {
            continue;
        }
        target.insert(k.clone(), v.clone());
    }
}

fn parse_component_entry(entry: &Value) -> Result<ParsedComponent, A2uiError> {
    let obj = entry.as_object().ok_or_else(|| {
        A2uiError::InvalidInput("each A2UI component entry must be a JSON object".to_string())
    })?;
    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            A2uiError::InvalidInput("A2UI component missing non-empty 'id'".to_string())
        })?
        .to_string();

    match obj.get("component") {
        // v0.8 style: { "id": "...", "component": { "Text": { ... } } }
        Some(Value::Object(comp_map)) => {
            if comp_map.len() != 1 {
                return Err(A2uiError::InvalidInput(format!(
                    "A2UI v0.8 component '{id}' must have exactly one component type key"
                )));
            }
            let (kind, raw_props) = comp_map.iter().next().unwrap();
            let props = raw_props.as_object().cloned().unwrap_or_default();
            Ok(ParsedComponent {
                id,
                kind: kind.clone(),
                props,
            })
        }
        // v0.9 / v1.0 flat style: { "id": "...", "component": "Text", "text": "..." }
        Some(Value::String(kind)) if !kind.trim().is_empty() => {
            let mut props = obj.clone();
            props.remove("id");
            props.remove("component");
            Ok(ParsedComponent {
                id,
                kind: kind.trim().to_string(),
                props,
            })
        }
        _ => {
            // Bare shorthand with `"type": "Text"`
            if let Some(kind) = obj
                .get("type")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let mut props = obj.clone();
                props.remove("id");
                props.remove("type");
                Ok(ParsedComponent {
                    id,
                    kind: kind.to_string(),
                    props,
                })
            } else {
                Err(A2uiError::InvalidInput(format!(
                    "A2UI component '{id}' missing valid 'component' descriptor"
                )))
            }
        }
    }
}

fn ingest_surface_block(
    block: &Map<String, Value>,
    surface_id: &mut Option<String>,
    root_id: &mut Option<String>,
    order: &mut Vec<String>,
    components: &mut BTreeMap<String, ParsedComponent>,
) -> Result<(), A2uiError> {
    if surface_id.is_none() {
        if let Some(sid) = block
            .get("surfaceId")
            .or_else(|| block.get("surface_id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            *surface_id = Some(sid.to_string());
        }
    }
    if root_id.is_none() {
        if let Some(rid) = block
            .get("root")
            .or_else(|| block.get("rootId"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            *root_id = Some(rid.to_string());
        }
    }
    if let Some(arr) = block.get("components").and_then(Value::as_array) {
        if components.len() + arr.len() > MAX_A2UI_COMPONENTS {
            return Err(A2uiError::TooManyComponents {
                count: components.len() + arr.len(),
                max: MAX_A2UI_COMPONENTS,
            });
        }
        for entry in arr {
            let parsed = parse_component_entry(entry)?;
            if !components.contains_key(&parsed.id) {
                order.push(parsed.id.clone());
            }
            components.insert(parsed.id.clone(), parsed);
        }
    }
    Ok(())
}

fn parse_a2ui_surface(input: &Value) -> Result<ParsedSurface, A2uiError> {
    scan_value_safety(input, 0)?;

    let mut surface_id: Option<String> = None;
    let mut root_id: Option<String> = None;
    let mut order: Vec<String> = Vec::new();
    let mut components: BTreeMap<String, ParsedComponent> = BTreeMap::new();
    let mut data_model: Map<String, Value> = Map::new();

    let messages: Vec<&Map<String, Value>> = match input {
        Value::Object(obj) => vec![obj],
        Value::Array(arr) => {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                let obj = item.as_object().ok_or_else(|| {
                    A2uiError::InvalidInput(
                        "A2UI message array entries must be objects".to_string(),
                    )
                })?;
                out.push(obj);
            }
            out
        }
        _ => {
            return Err(A2uiError::InvalidInput(
                "A2UI payload must be a JSON object or array of A2UI messages".to_string(),
            ));
        }
    };

    for msg in messages {
        if let Some(br) = msg.get("beginRendering").and_then(Value::as_object) {
            if surface_id.is_none() {
                surface_id = br
                    .get("surfaceId")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
            }
            if root_id.is_none() {
                root_id = br
                    .get("root")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
            }
        }
        if let Some(cs) = msg.get("createSurface").and_then(Value::as_object) {
            if surface_id.is_none() {
                surface_id = cs
                    .get("surfaceId")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
            }
        }
        if let Some(su) = msg.get("surfaceUpdate").and_then(Value::as_object) {
            ingest_surface_block(
                su,
                &mut surface_id,
                &mut root_id,
                &mut order,
                &mut components,
            )?;
        }
        if let Some(uc) = msg.get("updateComponents").and_then(Value::as_object) {
            ingest_surface_block(
                uc,
                &mut surface_id,
                &mut root_id,
                &mut order,
                &mut components,
            )?;
        }
        if msg.contains_key("components") {
            ingest_surface_block(
                msg,
                &mut surface_id,
                &mut root_id,
                &mut order,
                &mut components,
            )?;
        }
        if let Some(dm) = msg.get("dataModelUpdate") {
            merge_data_model(&mut data_model, dm);
        }
        if let Some(dm) = msg.get("updateDataModel") {
            merge_data_model(&mut data_model, dm);
        }
        if let Some(dm) = msg.get("dataModel") {
            merge_data_model(&mut data_model, dm);
        }
    }

    if components.is_empty() {
        return Err(A2uiError::InvalidInput(
            "A2UI payload contains no components".to_string(),
        ));
    }
    if components.len() > MAX_A2UI_COMPONENTS {
        return Err(A2uiError::TooManyComponents {
            count: components.len(),
            max: MAX_A2UI_COMPONENTS,
        });
    }

    if root_id.is_none() {
        if components.contains_key("root") {
            root_id = Some("root".to_string());
        } else {
            root_id = order.first().cloned();
        }
    }

    Ok(ParsedSurface {
        surface_id,
        root_id,
        components,
        data_model,
    })
}

fn lookup_data_path<'a>(data: &'a Map<String, Value>, raw_path: &str) -> Option<&'a Value> {
    let trimmed = raw_path.trim().trim_start_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    if let Some(direct) = data.get(trimmed) {
        return Some(direct);
    }
    let segments: Vec<&str> = if trimmed.contains('/') {
        trimmed.split('/').filter(|s| !s.is_empty()).collect()
    } else {
        trimmed.split('.').filter(|s| !s.is_empty()).collect()
    };
    let mut cur: Option<&Value> = None;
    for (i, seg) in segments.iter().enumerate() {
        cur = if i == 0 {
            data.get(*seg)
        } else {
            match cur {
                Some(Value::Object(obj)) => obj.get(*seg),
                Some(Value::Array(arr)) => seg.parse::<usize>().ok().and_then(|idx| arr.get(idx)),
                _ => None,
            }
        };
    }
    cur
}

fn resolve_bound_value(val: Option<&Value>, data: &Map<String, Value>) -> Option<Value> {
    let v = val?;
    match v {
        Value::Object(obj) => {
            if let Some(s) = obj.get("literalString") {
                return Some(s.clone());
            }
            if let Some(n) = obj.get("literalNumber") {
                return Some(n.clone());
            }
            if let Some(b) = obj.get("literalBoolean") {
                return Some(b.clone());
            }
            if let Some(a) = obj.get("literalArray") {
                return Some(a.clone());
            }
            if let Some(lit) = obj.get("literal") {
                return Some(lit.clone());
            }
            if let Some(path) = obj.get("path").and_then(Value::as_str) {
                return lookup_data_path(data, path).cloned();
            }
            None
        }
        other => Some(other.clone()),
    }
}

fn resolve_string(val: Option<&Value>, data: &Map<String, Value>) -> Option<String> {
    match resolve_bound_value(val, data)? {
        Value::String(s) => Some(s),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn resolve_f64(val: Option<&Value>, data: &Map<String, Value>) -> Option<f64> {
    match resolve_bound_value(val, data)? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

fn resolve_bool(val: Option<&Value>, data: &Map<String, Value>) -> Option<bool> {
    match resolve_bound_value(val, data)? {
        Value::Bool(b) => Some(b),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Some(true),
            "false" | "0" | "no" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn extract_child_ids(props: &Map<String, Value>) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(child) = props.get("child").and_then(Value::as_str) {
        out.push(child.to_string());
    }
    if let Some(children) = props.get("children") {
        match children {
            Value::Array(arr) => {
                for item in arr {
                    if let Some(id) = item.as_str() {
                        out.push(id.to_string());
                    }
                }
            }
            Value::Object(obj) => {
                if let Some(list) = obj.get("explicitList").and_then(Value::as_array) {
                    for item in list {
                        if let Some(id) = item.as_str() {
                            out.push(id.to_string());
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(tab_items) = props
        .get("tabItems")
        .or_else(|| props.get("tabs"))
        .and_then(Value::as_array)
    {
        for tab in tab_items {
            if let Some(child) = tab.get("child").and_then(Value::as_str) {
                out.push(child.to_string());
            }
        }
    }
    out
}

fn validate_graph_acyclic_and_bounded(
    surface: &ParsedSurface,
    node_id: &str,
    depth: usize,
    path: &mut HashSet<String>,
) -> Result<(), A2uiError> {
    if depth > MAX_A2UI_DEPTH {
        return Err(A2uiError::MaxDepthExceeded {
            depth,
            max: MAX_A2UI_DEPTH,
        });
    }
    if !path.insert(node_id.to_string()) {
        return Err(A2uiError::CycleDetected {
            node_id: node_id.to_string(),
        });
    }
    if let Some(comp) = surface.components.get(node_id) {
        for child_id in extract_child_ids(&comp.props) {
            validate_graph_acyclic_and_bounded(surface, &child_id, depth + 1, path)?;
        }
        if let Some(tpl_id) = comp
            .props
            .get("children")
            .and_then(Value::as_object)
            .and_then(|o| o.get("template"))
            .and_then(Value::as_object)
            .and_then(|t| t.get("componentId"))
            .and_then(Value::as_str)
        {
            validate_graph_acyclic_and_bounded(surface, tpl_id, depth + 1, path)?;
        }
    }
    path.remove(node_id);
    Ok(())
}

fn extract_choice_options(
    props: &Map<String, Value>,
    data: &Map<String, Value>,
) -> Vec<PanelFieldOption> {
    let mut options = Vec::new();
    let arr_val = props
        .get("options")
        .or_else(|| props.get("choices"))
        .or_else(|| props.get("items"));
    let resolved_arr = resolve_bound_value(arr_val, data);
    if let Some(Value::Array(arr)) = resolved_arr {
        for item in arr.into_iter().take(20) {
            match item {
                Value::String(s) if !s.trim().is_empty() => {
                    options.push(PanelFieldOption {
                        value: s.trim().to_string(),
                        label: s.trim().to_string(),
                    });
                }
                Value::Object(obj) => {
                    let val = resolve_string(obj.get("value"), data)
                        .or_else(|| resolve_string(obj.get("id"), data))
                        .or_else(|| resolve_string(obj.get("label"), data));
                    let lbl = resolve_string(obj.get("label"), data).or_else(|| val.clone());
                    if let (Some(v), Some(l)) = (val, lbl) {
                        if !v.trim().is_empty() {
                            options.push(PanelFieldOption {
                                value: v.trim().to_string(),
                                label: l.trim().to_string(),
                            });
                        }
                    }
                }
                _ => {}
            }
        }
    }
    options
}

fn normalize_tone_str(raw: Option<String>) -> String {
    match raw
        .as_deref()
        .map(str::trim)
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("positive" | "success" | "ok" | "green") => "positive".to_string(),
        Some("warning" | "warn" | "amber" | "orange") => "warning".to_string(),
        Some("destructive" | "danger" | "error" | "critical" | "red") => "destructive".to_string(),
        _ => "neutral".to_string(),
    }
}

fn tone_from_opt(raw: Option<String>) -> Option<Tone> {
    match raw
        .as_deref()
        .map(str::trim)
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("positive" | "success" | "ok" | "green") => Some(Tone::Positive),
        Some("warning" | "warn" | "amber" | "orange") => Some(Tone::Warning),
        Some("destructive" | "danger" | "error" | "critical" | "red") => Some(Tone::Danger),
        Some("accent" | "primary" | "blue") => Some(Tone::Accent),
        Some("neutral") => Some(Tone::Neutral),
        _ => None,
    }
}

// -----------------------------------------------------------------------------
// Target A: Ephemeral Canonical Panel Lowering
// -----------------------------------------------------------------------------

struct PanelLoweringState {
    title: Option<String>,
    summary_lines: Vec<String>,
    sections: Vec<PanelSection>,
    current_section_items: Vec<PanelSectionItem>,
    fields: Vec<PanelField>,
    used_field_ids: BTreeSet<String>,
    actions: Vec<PanelAction>,
    used_action_ids: BTreeSet<String>,
    degraded: Vec<String>,
}

impl PanelLoweringState {
    fn new() -> Self {
        Self {
            title: None,
            summary_lines: Vec::new(),
            sections: Vec::new(),
            current_section_items: Vec::new(),
            fields: Vec::new(),
            used_field_ids: BTreeSet::new(),
            actions: Vec::new(),
            used_action_ids: BTreeSet::new(),
            degraded: Vec::new(),
        }
    }

    fn alloc_field_id(&mut self, raw: &str) -> String {
        let base = sanitize_field_id(raw, self.fields.len() + 1);
        if self.used_field_ids.insert(base.clone()) {
            return base;
        }
        for suffix in 2..=64 {
            let candidate = format!("{}_{suffix}", truncate_chars(&base, 44));
            if self.used_field_ids.insert(candidate.clone()) {
                return candidate;
            }
        }
        format!("field_{}", self.fields.len() + 1)
    }

    fn alloc_action_id(&mut self, raw: &str) -> String {
        let base = sanitize_field_id(raw, self.actions.len() + 1);
        if self.used_action_ids.insert(base.clone()) {
            return base;
        }
        for suffix in 2..=32 {
            let candidate = format!("{}_{suffix}", truncate_chars(&base, 44));
            if self.used_action_ids.insert(candidate.clone()) {
                return candidate;
            }
        }
        format!("action_{}", self.actions.len() + 1)
    }

    fn flush_orphan_items(&mut self, title: &str) {
        if !self.current_section_items.is_empty() && self.sections.len() < 8 {
            let items: Vec<PanelSectionItem> =
                self.current_section_items.drain(..).take(20).collect();
            self.sections.push(PanelSection {
                id: None,
                title: truncate_chars(title, 80),
                items,
                kind: None,
                code_diff: None,
                log_stream: None,
                json_tree: None,
                artifact_canvas: None,
                node_graph: None,
                interval_track: None,
                choice_cards: None,
            });
        } else {
            self.current_section_items.clear();
        }
    }
}

fn walk_for_panel(
    surface: &ParsedSurface,
    node_id: &str,
    depth: usize,
    in_card: bool,
    state: &mut PanelLoweringState,
) {
    if depth > MAX_A2UI_DEPTH {
        return;
    }
    let Some(comp) = surface.components.get(node_id) else {
        return;
    };
    let kind_lower = comp.kind.to_ascii_lowercase();
    let dm = &surface.data_model;

    match kind_lower.as_str() {
        "card" | "section" => {
            let card_title = resolve_string(comp.props.get("title"), dm)
                .or_else(|| resolve_string(comp.props.get("label"), dm));
            let saved_items = std::mem::take(&mut state.current_section_items);
            for child_id in extract_child_ids(&comp.props) {
                walk_for_panel(surface, &child_id, depth + 1, true, state);
            }
            if !state.current_section_items.is_empty() && state.sections.len() < 8 {
                let title = card_title.unwrap_or_else(|| "Details".to_string());
                let items = state.current_section_items.drain(..).take(20).collect();
                state.sections.push(PanelSection {
                    id: None,
                    title: truncate_chars(&title, 80),
                    items,
                    kind: None,
                    code_diff: None,
                    log_stream: None,
                    json_tree: None,
                    artifact_canvas: None,
                    node_graph: None,
                    interval_track: None,
                    choice_cards: None,
                });
            }
            state.current_section_items = saved_items;
        }
        "column" | "row" | "vstack" | "hstack" | "container" | "box" | "tabs" => {
            // If a Row contains exactly 2 Text children, emit a neat key/value section item.
            let children = extract_child_ids(&comp.props);
            if matches!(kind_lower.as_str(), "row" | "hstack") && children.len() == 2 {
                let c0 = surface.components.get(&children[0]);
                let c1 = surface.components.get(&children[1]);
                if let (Some(a), Some(b)) = (c0, c1) {
                    if a.kind.eq_ignore_ascii_case("text") && b.kind.eq_ignore_ascii_case("text") {
                        let k = resolve_string(
                            a.props.get("text").or_else(|| a.props.get("content")),
                            dm,
                        )
                        .unwrap_or_default();
                        let v = resolve_string(
                            b.props.get("text").or_else(|| b.props.get("content")),
                            dm,
                        )
                        .unwrap_or_default();
                        let tone = normalize_tone_str(
                            resolve_string(b.props.get("tone"), dm)
                                .or_else(|| resolve_string(a.props.get("tone"), dm)),
                        );
                        if !k.trim().is_empty() || !v.trim().is_empty() {
                            if state.current_section_items.len() < 20 {
                                state.current_section_items.push(PanelSectionItem {
                                    label: truncate_chars(k.trim(), 120),
                                    value: truncate_chars(v.trim(), 500),
                                    tone,
                                });
                            }
                            return;
                        }
                    }
                }
            }
            for child_id in children {
                walk_for_panel(surface, &child_id, depth + 1, in_card, state);
            }
        }
        "text" | "heading" => {
            let text = resolve_string(
                comp.props
                    .get("text")
                    .or_else(|| comp.props.get("content"))
                    .or_else(|| comp.props.get("value")),
                dm,
            )
            .unwrap_or_default();
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return;
            }
            let hint = resolve_string(
                comp.props
                    .get("usageHint")
                    .or_else(|| comp.props.get("variant"))
                    .or_else(|| comp.props.get("style")),
                dm,
            )
            .unwrap_or_default()
            .to_ascii_lowercase();
            let tone = normalize_tone_str(resolve_string(comp.props.get("tone"), dm));

            if state.title.is_none()
                && (hint == "h1" || hint == "h2" || hint == "headline" || kind_lower == "heading")
            {
                state.title = Some(truncate_chars(trimmed, 120));
            } else if in_card {
                if state.current_section_items.len() < 20 {
                    let label = resolve_string(comp.props.get("label"), dm).unwrap_or_else(|| {
                        if hint == "h2" || hint == "h3" {
                            "Heading".to_string()
                        } else {
                            "Note".to_string()
                        }
                    });
                    state.current_section_items.push(PanelSectionItem {
                        label: truncate_chars(label.trim(), 120),
                        value: truncate_chars(trimmed, 500),
                        tone,
                    });
                }
            } else {
                state.summary_lines.push(trimmed.to_string());
            }
        }
        "metric" | "stat" | "metriccard" => {
            let label = resolve_string(
                comp.props.get("label").or_else(|| comp.props.get("title")),
                dm,
            )
            .unwrap_or_else(|| comp.id.clone());
            let value = resolve_string(comp.props.get("value"), dm).unwrap_or_default();
            let tone = normalize_tone_str(resolve_string(comp.props.get("tone"), dm));
            if state.current_section_items.len() < 20 {
                state.current_section_items.push(PanelSectionItem {
                    label: truncate_chars(label.trim(), 120),
                    value: truncate_chars(value.trim(), 500),
                    tone,
                });
            }
        }
        "textfield" | "textinput" | "textarea" | "datetimeinput" => {
            if state.fields.len() >= 16 {
                return;
            }
            let raw_id =
                resolve_string(comp.props.get("name"), dm).unwrap_or_else(|| comp.id.clone());
            let id = state.alloc_field_id(&raw_id);
            let label = resolve_string(comp.props.get("label"), dm).unwrap_or_else(|| id.clone());
            let input_type = resolve_string(
                comp.props
                    .get("textFieldType")
                    .or_else(|| comp.props.get("type")),
                dm,
            )
            .unwrap_or_default()
            .to_ascii_lowercase();
            let field_type = match (kind_lower.as_str(), input_type.as_str()) {
                ("textarea", _) | (_, "longtext" | "multiline") => "multiline",
                (_, "number" | "integer" | "decimal") => "number",
                _ => "text",
            }
            .to_string();
            let default_value = resolve_bound_value(
                comp.props
                    .get("text")
                    .or_else(|| comp.props.get("value"))
                    .or_else(|| comp.props.get("defaultValue")),
                dm,
            );
            let placeholder = resolve_string(comp.props.get("placeholder"), dm);
            let required = resolve_bool(comp.props.get("required"), dm).unwrap_or(false);
            state.fields.push(PanelField {
                id,
                label: truncate_chars(label.trim(), 120),
                field_type,
                required,
                default_value,
                placeholder,
                options: Vec::new(),
                min: resolve_f64(comp.props.get("min"), dm),
                max: resolve_f64(comp.props.get("max"), dm),
            });
        }
        "checkbox" | "switch" | "toggle" => {
            if state.fields.len() >= 16 {
                return;
            }
            let raw_id =
                resolve_string(comp.props.get("name"), dm).unwrap_or_else(|| comp.id.clone());
            let id = state.alloc_field_id(&raw_id);
            let label = resolve_string(comp.props.get("label"), dm).unwrap_or_else(|| id.clone());
            let default_bool = resolve_bool(
                comp.props
                    .get("value")
                    .or_else(|| comp.props.get("checked")),
                dm,
            )
            .unwrap_or(false);
            state.fields.push(PanelField {
                id,
                label: truncate_chars(label.trim(), 120),
                field_type: "bool".to_string(),
                required: false,
                default_value: Some(Value::Bool(default_bool)),
                placeholder: None,
                options: Vec::new(),
                min: None,
                max: None,
            });
        }
        "slider" | "numberinput" => {
            if state.fields.len() >= 16 {
                return;
            }
            let raw_id =
                resolve_string(comp.props.get("name"), dm).unwrap_or_else(|| comp.id.clone());
            let id = state.alloc_field_id(&raw_id);
            let label = resolve_string(comp.props.get("label"), dm).unwrap_or_else(|| id.clone());
            let min = resolve_f64(
                comp.props.get("min").or_else(|| comp.props.get("minValue")),
                dm,
            );
            let max = resolve_f64(
                comp.props.get("max").or_else(|| comp.props.get("maxValue")),
                dm,
            );
            let default_num = resolve_f64(comp.props.get("value"), dm).or(min);
            state.fields.push(PanelField {
                id,
                label: truncate_chars(label.trim(), 120),
                field_type: "number".to_string(),
                required: resolve_bool(comp.props.get("required"), dm).unwrap_or(false),
                default_value: default_num
                    .and_then(serde_json::Number::from_f64)
                    .map(Value::Number),
                placeholder: None,
                options: Vec::new(),
                min,
                max,
            });
        }
        "choicepicker" | "multiplechoice" | "select" | "dropdown" => {
            if state.fields.len() >= 16 {
                return;
            }
            let raw_id =
                resolve_string(comp.props.get("name"), dm).unwrap_or_else(|| comp.id.clone());
            let id = state.alloc_field_id(&raw_id);
            let label = resolve_string(comp.props.get("label"), dm).unwrap_or_else(|| id.clone());
            let mut options = extract_choice_options(&comp.props, dm);
            if options.is_empty() {
                options.push(PanelFieldOption {
                    value: "default".to_string(),
                    label: "Default".to_string(),
                });
            }
            let default_val = resolve_string(
                comp.props
                    .get("value")
                    .or_else(|| comp.props.get("selections")),
                dm,
            )
            .or_else(|| options.first().map(|o| o.value.clone()));
            state.fields.push(PanelField {
                id,
                label: truncate_chars(label.trim(), 120),
                field_type: "enum".to_string(),
                required: resolve_bool(comp.props.get("required"), dm).unwrap_or(false),
                default_value: default_val.map(Value::String),
                placeholder: None,
                options,
                min: None,
                max: None,
            });
        }
        "button" => {
            if state.actions.len() >= 5 {
                return;
            }
            // Button label can come from `label`, `text`, or its `child` Text component.
            let mut label = resolve_string(
                comp.props.get("label").or_else(|| comp.props.get("text")),
                dm,
            );
            if label.is_none() {
                if let Some(child_id) = comp.props.get("child").and_then(Value::as_str) {
                    if let Some(child_comp) = surface.components.get(child_id) {
                        label = resolve_string(
                            child_comp
                                .props
                                .get("text")
                                .or_else(|| child_comp.props.get("label")),
                            dm,
                        );
                    }
                }
            }
            let action_name = comp
                .props
                .get("action")
                .and_then(|a| {
                    a.as_str()
                        .map(str::to_string)
                        .or_else(|| a.get("name").and_then(Value::as_str).map(str::to_string))
                })
                .unwrap_or_else(|| comp.id.clone());
            let id = state.alloc_action_id(&action_name);
            let label = label
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| id.clone());
            let raw_style = resolve_string(
                comp.props
                    .get("style")
                    .or_else(|| comp.props.get("variant")),
                dm,
            )
            .unwrap_or_default()
            .to_ascii_lowercase();
            let style = if raw_style == "destructive" || raw_style == "danger" {
                "destructive"
            } else if raw_style == "primary"
                || resolve_bool(comp.props.get("primary"), dm).unwrap_or(false)
                || state.actions.is_empty()
            {
                "primary"
            } else {
                "secondary"
            }
            .to_string();
            state.actions.push(PanelAction {
                id,
                label: truncate_chars(&label, 48),
                style,
            });
        }
        "code_diff" | "codediff" | "diff" => {
            if state.sections.len() < 8 {
                let title = resolve_string(comp.props.get("title"), dm)
                    .or_else(|| {
                        resolve_string(
                            comp.props
                                .get("filePath")
                                .or_else(|| comp.props.get("file_path")),
                            dm,
                        )
                    })
                    .unwrap_or_else(|| "Code Diff".to_string());
                let file_path = resolve_string(
                    comp.props
                        .get("filePath")
                        .or_else(|| comp.props.get("file_path")),
                    dm,
                );
                let language = resolve_string(comp.props.get("language"), dm);
                let diff_text = resolve_string(
                    comp.props
                        .get("diff")
                        .or_else(|| comp.props.get("diffText"))
                        .or_else(|| comp.props.get("diff_text")),
                    dm,
                );
                let before_text = resolve_string(
                    comp.props
                        .get("before")
                        .or_else(|| comp.props.get("beforeText"))
                        .or_else(|| comp.props.get("before_text")),
                    dm,
                );
                let after_text = resolve_string(
                    comp.props
                        .get("after")
                        .or_else(|| comp.props.get("afterText"))
                        .or_else(|| comp.props.get("after_text")),
                    dm,
                );
                state.sections.push(PanelSection {
                    id: Some(comp.id.clone()),
                    title: truncate_chars(&title, 80),
                    items: Vec::new(),
                    kind: Some("code_diff".to_string()),
                    code_diff: Some(PanelCodeDiffSpec {
                        file_path,
                        language,
                        diff_text,
                        before_text,
                        after_text,
                    }),
                    log_stream: None,
                    json_tree: None,
                    artifact_canvas: None,
                    node_graph: None,
                    interval_track: None,
                    choice_cards: None,
                });
            }
        }
        "log_stream" | "logstream" | "logs" => {
            if state.sections.len() < 8 {
                let title = resolve_string(comp.props.get("title"), dm)
                    .unwrap_or_else(|| "Log Stream".to_string());
                let raw_log = resolve_string(
                    comp.props
                        .get("rawLog")
                        .or_else(|| comp.props.get("raw_log"))
                        .or_else(|| comp.props.get("text")),
                    dm,
                );
                let entries = extract_a2ui_log_entries(&comp.props, dm);
                let default_collapsed = comp
                    .props
                    .get("defaultCollapsed")
                    .or_else(|| comp.props.get("default_collapsed"))
                    .and_then(Value::as_bool);
                state.sections.push(PanelSection {
                    id: Some(comp.id.clone()),
                    title: truncate_chars(&title, 80),
                    items: Vec::new(),
                    kind: Some("log_stream".to_string()),
                    code_diff: None,
                    log_stream: Some(PanelLogStreamSpec {
                        entries,
                        raw_log,
                        default_collapsed,
                    }),
                    json_tree: None,
                    artifact_canvas: None,
                    node_graph: None,
                    interval_track: None,
                    choice_cards: None,
                });
            }
        }
        "json_tree" | "jsontree" | "jsonviewer" | "tree" => {
            if state.sections.len() < 8 {
                let title = resolve_string(comp.props.get("title"), dm)
                    .unwrap_or_else(|| "JSON Tree".to_string());
                let json_text =
                    extract_a2ui_json_text(&comp.props, dm).unwrap_or_else(|| "{}".to_string());
                let initial_expand_depth = comp
                    .props
                    .get("initialExpandDepth")
                    .or_else(|| comp.props.get("initial_expand_depth"))
                    .and_then(Value::as_u64)
                    .and_then(|v| u32::try_from(v.min(6)).ok());
                state.sections.push(PanelSection {
                    id: Some(comp.id.clone()),
                    title: truncate_chars(&title, 80),
                    items: Vec::new(),
                    kind: Some("json_tree".to_string()),
                    code_diff: None,
                    log_stream: None,
                    json_tree: Some(PanelJsonTreeSpec {
                        json_text,
                        initial_expand_depth,
                    }),
                    artifact_canvas: None,
                    node_graph: None,
                    interval_track: None,
                    choice_cards: None,
                });
            }
        }
        "artifact_canvas" | "artifactcanvas" | "visual_proof" | "visualproof" | "image_proof" => {
            if state.sections.len() < 8 {
                let title = resolve_string(comp.props.get("title"), dm)
                    .unwrap_or_else(|| "Visual Verification".to_string());
                let spec = extract_a2ui_artifact_canvas_spec(&comp.props, dm);
                state.sections.push(PanelSection {
                    id: Some(comp.id.clone()),
                    title: truncate_chars(&title, 80),
                    items: Vec::new(),
                    kind: Some("artifact_canvas".to_string()),
                    code_diff: None,
                    log_stream: None,
                    json_tree: None,
                    artifact_canvas: Some(spec),
                    node_graph: None,
                    interval_track: None,
                    choice_cards: None,
                });
            }
        }
        "node_graph" | "nodegraph" | "system_map" | "systemmap" | "dag" => {
            if state.sections.len() < 8 {
                let title = resolve_string(comp.props.get("title"), dm)
                    .unwrap_or_else(|| "Topology".to_string());
                let spec = extract_a2ui_node_graph_spec(&comp.props, dm);
                state.sections.push(PanelSection {
                    id: Some(comp.id.clone()),
                    title: truncate_chars(&title, 80),
                    items: Vec::new(),
                    kind: Some("node_graph".to_string()),
                    code_diff: None,
                    log_stream: None,
                    json_tree: None,
                    artifact_canvas: None,
                    node_graph: Some(spec),
                    interval_track: None,
                    choice_cards: None,
                });
            }
        }
        "interval_track" | "intervaltrack" | "span_waterfall" | "spanwaterfall" | "waterfall"
        | "gantt" => {
            if state.sections.len() < 8 {
                let title = resolve_string(comp.props.get("title"), dm)
                    .unwrap_or_else(|| "Timeline".to_string());
                let spec = extract_a2ui_interval_track_spec(&comp.props, dm);
                state.sections.push(PanelSection {
                    id: Some(comp.id.clone()),
                    title: truncate_chars(&title, 80),
                    items: Vec::new(),
                    kind: Some("interval_track".to_string()),
                    code_diff: None,
                    log_stream: None,
                    json_tree: None,
                    artifact_canvas: None,
                    node_graph: None,
                    interval_track: Some(spec),
                    choice_cards: None,
                });
            }
        }
        "choice_cards" | "choicecards" | "decision_matrix" | "decisionmatrix" | "options" => {
            if state.sections.len() < 8 {
                let title = resolve_string(comp.props.get("title"), dm)
                    .unwrap_or_else(|| "Options".to_string());
                let spec = extract_a2ui_choice_cards_spec(&comp.props, dm);
                state.sections.push(PanelSection {
                    id: Some(comp.id.clone()),
                    title: truncate_chars(&title, 80),
                    items: Vec::new(),
                    kind: Some("choice_cards".to_string()),
                    code_diff: None,
                    log_stream: None,
                    json_tree: None,
                    artifact_canvas: None,
                    node_graph: None,
                    interval_track: None,
                    choice_cards: Some(spec),
                });
            }
        }
        "divider" | "spacer" => {
            // Structural separator handled natively by section/card boundaries.
        }
        "image" => {
            let _url = resolve_string(comp.props.get("url").or_else(|| comp.props.get("src")), dm)
                .unwrap_or_default();
            state.degraded.push(format!("Image({})", comp.id));
        }
        _ => {
            state.degraded.push(format!("{}({})", comp.kind, comp.id));
        }
    }
}

/// Lowers an A2UI v0.8 / v0.9 / v1.0 surface JSON payload into a [`CanonicalPanelSpec`].
pub fn lower_a2ui_to_panel_spec(
    input: &Value,
    fallback_title: Option<&str>,
    island_id: Option<String>,
) -> Result<CanonicalPanelSpec, A2uiError> {
    let surface = parse_a2ui_surface(input)?;
    let root = surface
        .root_id
        .as_deref()
        .ok_or_else(|| A2uiError::InvalidInput("A2UI surface has no root component".to_string()))?;

    let mut path = HashSet::new();
    validate_graph_acyclic_and_bounded(&surface, root, 1, &mut path)?;

    let mut state = PanelLoweringState::new();
    walk_for_panel(&surface, root, 1, false, &mut state);
    state.flush_orphan_items("Details");

    let title = state
        .title
        .or_else(|| {
            fallback_title
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| truncate_chars(s, 120))
        })
        .or_else(|| surface.surface_id.clone().map(|s| truncate_chars(&s, 120)))
        .unwrap_or_else(|| "Decision Request".to_string());

    let summary = truncate_chars(&state.summary_lines.join("\n"), 2000);

    if state.actions.is_empty() {
        state.actions.push(PanelAction {
            id: "confirm".to_string(),
            label: "Confirm".to_string(),
            style: "primary".to_string(),
        });
    }

    Ok(CanonicalPanelSpec {
        schema_version: CANONICAL_PANEL_SCHEMA_VERSION,
        kind: "a2ui_panel".to_string(),
        title,
        summary,
        island_id,
        sections: state.sections,
        fields: state.fields,
        actions: state.actions,
        allow_comment: true,
        degraded_components: state.degraded,
        preset: None,
    })
}

// -----------------------------------------------------------------------------
// Target B: Persistent IR v1.0 Island Lowering (38 frozen ViewNodeKind variants)
// -----------------------------------------------------------------------------

struct FormFieldCollected {
    field_id: String,
    label: String,
    placeholder: Option<String>,
    field_spec: FieldSpec,
    input_style: FieldInputStyle,
}

struct IslandLoweringState {
    next_id: usize,
    title: Option<String>,
    subtitle: Option<String>,
    entities: BTreeMap<String, EntitySpec>,
    state_fields: BTreeMap<String, StateFieldSpec>,
    queries: BTreeMap<String, QuerySpec>,
    actions: BTreeMap<String, ActionDef>,
    form_fields: Vec<FormFieldCollected>,
    used_form_field_ids: BTreeSet<String>,
    form_submit_label: Option<String>,
    degraded: Vec<String>,
    list_entity: Option<String>,
    initial_rows: Vec<BTreeMap<String, Value>>,
    has_v1_1_node: bool,
    has_v1_2_node: bool,
}

impl IslandLoweringState {
    fn new() -> Self {
        Self {
            next_id: 1,
            title: None,
            subtitle: None,
            entities: BTreeMap::new(),
            state_fields: BTreeMap::new(),
            queries: BTreeMap::new(),
            actions: BTreeMap::new(),
            form_fields: Vec::new(),
            used_form_field_ids: BTreeSet::new(),
            form_submit_label: None,
            degraded: Vec::new(),
            list_entity: None,
            initial_rows: Vec::new(),
            has_v1_1_node: false,
            has_v1_2_node: false,
        }
    }

    fn alloc_node_id(&mut self) -> String {
        let id = format!("a2ui_n_{}", self.next_id);
        self.next_id += 1;
        id
    }

    fn alloc_form_field_id(&mut self, raw: &str) -> String {
        let base = sanitize_field_id(raw, self.form_fields.len() + 1);
        if self.used_form_field_ids.insert(base.clone()) {
            return base;
        }
        for suffix in 2..=64 {
            let candidate = format!("{}_{suffix}", truncate_chars(&base, 44));
            if self.used_form_field_ids.insert(candidate.clone()) {
                return candidate;
            }
        }
        format!("field_{}", self.form_fields.len() + 1)
    }

    fn make_node(&mut self, kind: ViewNodeKind) -> ViewNode {
        ViewNode {
            id: self.alloc_node_id(),
            column: None,
            node_style: None,
            tone_expr: None,
            cross_filter: None,
            kind,
        }
    }
}

fn infer_field_type_from_value(v: &Value) -> FieldType {
    match v {
        Value::Bool(_) => FieldType::Bool,
        Value::Number(_) => FieldType::Number,
        _ => FieldType::Text,
    }
}

fn build_list_entity_and_rows(
    data_binding: Option<&str>,
    data_model: &Map<String, Value>,
) -> (
    EntitySpec,
    Vec<BTreeMap<String, Value>>,
    String,
    Option<String>,
) {
    let raw_rows: Vec<Map<String, Value>> = data_binding
        .and_then(|p| lookup_data_path(data_model, p))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| match item {
                    Value::Object(obj) => Some(obj.clone()),
                    Value::String(s) => {
                        let mut m = Map::new();
                        m.insert("title".to_string(), Value::String(s.clone()));
                        Some(m)
                    }
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();

    let mut fields: BTreeMap<String, FieldSpec> = BTreeMap::new();
    let mut key_map: BTreeMap<String, String> = BTreeMap::new();

    for row in &raw_rows {
        for (raw_k, val) in row {
            if matches!(val, Value::Object(_) | Value::Array(_) | Value::Null) {
                continue;
            }
            let safe_k = key_map
                .entry(raw_k.clone())
                .or_insert_with(|| sanitize_field_id(raw_k, fields.len() + 1))
                .clone();
            fields.entry(safe_k).or_insert_with(|| FieldSpec {
                field_type: infer_field_type_from_value(val),
                required: false,
                default: None,
                min: None,
                max: None,
                enum_values: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            });
        }
    }

    if fields.is_empty() {
        fields.insert(
            "title".to_string(),
            FieldSpec {
                field_type: FieldType::Text,
                required: true,
                default: None,
                min: None,
                max: None,
                enum_values: None,
                enum_labels: None,
                index_slot: Some(IndexSlot::Text1),
                deprecated_at: None,
                system: false,
            },
        );
    } else if let Some((_, first_text)) = fields
        .iter_mut()
        .find(|(_, spec)| spec.field_type == FieldType::Text)
    {
        first_text.index_slot = Some(IndexSlot::Text1);
    }

    let title_field = if fields.contains_key("title") {
        "title".to_string()
    } else if fields.contains_key("name") {
        "name".to_string()
    } else {
        fields
            .iter()
            .find(|(_, spec)| spec.field_type == FieldType::Text)
            .or_else(|| fields.iter().next())
            .map(|(k, _)| k.clone())
            .unwrap_or_else(|| "title".to_string())
    };
    let subtitle_field = fields
        .keys()
        .find(|k| k.as_str() != title_field.as_str())
        .cloned();

    let mut normalized_rows = Vec::with_capacity(raw_rows.len());
    for row in raw_rows {
        let mut out = BTreeMap::new();
        for (raw_k, val) in row {
            if let Some(safe_k) = key_map.get(&raw_k) {
                if let Some(spec) = fields.get(safe_k) {
                    let coerced = match (spec.field_type, &val) {
                        (FieldType::Text, Value::Number(n)) => Value::String(n.to_string()),
                        (FieldType::Text, Value::Bool(b)) => Value::String(b.to_string()),
                        _ => val,
                    };
                    if !matches!(coerced, Value::Object(_) | Value::Array(_) | Value::Null) {
                        out.insert(safe_k.clone(), coerced);
                    }
                }
            }
        }
        if !out.is_empty() {
            normalized_rows.push(out);
        }
    }

    let entity_spec = EntitySpec {
        label: Some("Item".to_string()),
        fields,
    };
    (entity_spec, normalized_rows, title_field, subtitle_field)
}

fn lower_component_to_nodes(
    surface: &ParsedSurface,
    node_id: &str,
    depth: usize,
    state: &mut IslandLoweringState,
) -> Vec<ViewNode> {
    if depth > MAX_A2UI_DEPTH {
        return Vec::new();
    }
    let Some(comp) = surface.components.get(node_id) else {
        return Vec::new();
    };
    let kind_lower = comp.kind.to_ascii_lowercase();
    let dm = &surface.data_model;

    match kind_lower.as_str() {
        "card" | "section" => {
            let title = resolve_string(comp.props.get("title"), dm)
                .or_else(|| resolve_string(comp.props.get("label"), dm));
            let subtitle = resolve_string(comp.props.get("subtitle"), dm);
            let mut children = Vec::new();
            for cid in extract_child_ids(&comp.props) {
                children.extend(lower_component_to_nodes(surface, &cid, depth + 1, state));
            }
            if children.is_empty() && title.is_none() {
                return Vec::new();
            }
            vec![state.make_node(ViewNodeKind::Section {
                title,
                subtitle,
                variant: Some(SectionVariant::Card),
                children,
            })]
        }
        "column" | "vstack" | "container" | "box" => {
            let mut children = Vec::new();
            for cid in extract_child_ids(&comp.props) {
                children.extend(lower_component_to_nodes(surface, &cid, depth + 1, state));
            }
            if children.is_empty() {
                return Vec::new();
            }
            // Flatten single-child wrappers at root to keep depth shallow.
            if depth == 1 {
                return children;
            }
            vec![state.make_node(ViewNodeKind::VStack {
                spacing: None,
                alignment: None,
                children,
            })]
        }
        "row" | "hstack" => {
            let mut children = Vec::new();
            for cid in extract_child_ids(&comp.props) {
                children.extend(lower_component_to_nodes(surface, &cid, depth + 1, state));
            }
            if children.is_empty() {
                return Vec::new();
            }
            // If all children are MetricCards, wrap in a MetricGrid for crisp KPI layout.
            let all_metrics = children
                .iter()
                .all(|n| matches!(n.kind, ViewNodeKind::MetricCard { .. }));
            if all_metrics {
                let cols = u8::try_from(children.len().clamp(1, 3)).ok();
                return vec![state.make_node(ViewNodeKind::MetricGrid {
                    columns: cols,
                    children,
                })];
            }
            vec![state.make_node(ViewNodeKind::HStack {
                spacing: None,
                alignment: None,
                children,
            })]
        }
        "tabs" => {
            let mut tabs = Vec::new();
            let mut children = Vec::new();
            if let Some(arr) = comp
                .props
                .get("tabItems")
                .or_else(|| comp.props.get("tabs"))
                .and_then(Value::as_array)
            {
                for (idx, tab) in arr.iter().enumerate().take(6) {
                    let tab_label =
                        resolve_string(tab.get("title").or_else(|| tab.get("label")), dm)
                            .unwrap_or_else(|| format!("Tab {}", idx + 1));
                    let tab_id = format!("tab_{}", idx + 1);
                    let child_nodes = tab
                        .get("child")
                        .and_then(Value::as_str)
                        .map(|cid| lower_component_to_nodes(surface, cid, depth + 1, state))
                        .unwrap_or_default();
                    let tab_child = if child_nodes.len() == 1 {
                        child_nodes.into_iter().next().unwrap()
                    } else {
                        state.make_node(ViewNodeKind::VStack {
                            spacing: None,
                            alignment: None,
                            children: child_nodes,
                        })
                    };
                    tabs.push(FrameTabSpec {
                        id: tab_id,
                        label: tab_label,
                        icon: None,
                    });
                    children.push(tab_child);
                }
            }
            if tabs.is_empty() {
                return Vec::new();
            }
            let state_key = format!("active_tab_{}", state.state_fields.len() + 1);
            state.state_fields.insert(
                state_key.clone(),
                StateFieldSpec {
                    field_type: FieldType::Text,
                    default: HolmValue::Text(tabs[0].id.clone()),
                },
            );
            vec![state.make_node(ViewNodeKind::LayoutFrame {
                frame_kind: LayoutFrameKind::Tabs,
                columns: None,
                state_key: Some(state_key),
                data: None,
                tabs,
                lenses: Vec::new(),
                snap: None,
                card_layout: None,
                children,
            })]
        }
        "text" | "heading" => {
            let content = resolve_string(
                comp.props
                    .get("text")
                    .or_else(|| comp.props.get("content"))
                    .or_else(|| comp.props.get("value")),
                dm,
            )
            .unwrap_or_default();
            let trimmed = content.trim();
            if trimmed.is_empty() {
                return Vec::new();
            }
            let hint = resolve_string(
                comp.props
                    .get("usageHint")
                    .or_else(|| comp.props.get("variant"))
                    .or_else(|| comp.props.get("style")),
                dm,
            )
            .unwrap_or_default()
            .to_ascii_lowercase();
            let style = match (kind_lower.as_str(), hint.as_str()) {
                ("heading", _) | (_, "h1" | "headline") => TextStyle::Headline,
                (_, "h2" | "h3" | "subheadline") => TextStyle::Subheadline,
                (_, "caption" | "small") => TextStyle::Caption,
                (_, "code" | "monospace") => TextStyle::Monospace,
                _ => TextStyle::Body,
            };
            if state.title.is_none() && style == TextStyle::Headline {
                state.title = Some(truncate_chars(trimmed, 80));
            } else if state.subtitle.is_none() && style == TextStyle::Subheadline {
                state.subtitle = Some(truncate_chars(trimmed, 160));
            }
            let tone = tone_from_opt(resolve_string(comp.props.get("tone"), dm));
            vec![state.make_node(ViewNodeKind::Text {
                content: trimmed.to_string(),
                style: Some(style),
                tone,
            })]
        }
        "metric" | "stat" | "metriccard" => {
            let label = resolve_string(
                comp.props.get("label").or_else(|| comp.props.get("title")),
                dm,
            )
            .unwrap_or_else(|| comp.id.clone());
            let value =
                resolve_string(comp.props.get("value"), dm).unwrap_or_else(|| "—".to_string());
            let subtitle = resolve_string(comp.props.get("subtitle"), dm);
            let tone = tone_from_opt(resolve_string(comp.props.get("tone"), dm));
            vec![state.make_node(ViewNodeKind::MetricCard {
                label,
                value,
                subtitle,
                tone,
                variant: Some(MetricCardVariant::Tile),
                target: None,
                spark_data: None,
            })]
        }
        "list" => {
            let binding = comp
                .props
                .get("children")
                .and_then(Value::as_object)
                .and_then(|o| o.get("template"))
                .and_then(Value::as_object)
                .and_then(|t| t.get("dataBinding"))
                .and_then(Value::as_str)
                .or_else(|| comp.props.get("dataBinding").and_then(Value::as_str))
                .or_else(|| comp.props.get("itemsPath").and_then(Value::as_str));

            let (entity_spec, rows, title_field, subtitle_field) =
                build_list_entity_and_rows(binding, dm);
            let entity_name = "a2ui_item".to_string();
            let query_id = "all_a2ui_items".to_string();
            state
                .entities
                .entry(entity_name.clone())
                .or_insert(entity_spec);
            state.queries.entry(query_id.clone()).or_insert(QuerySpec {
                source_island_id: None,
                fallback_empty_label: None,
                entity: entity_name.clone(),
                filter: None,
                group_by: None,
                group_alias: None,
                fill_empty_buckets: None,
                aggregate: BTreeMap::new(),
                compute: BTreeMap::new(),
                order_by: None,
                limit: Some(100),
            });
            if state.list_entity.is_none() {
                state.list_entity = Some(entity_name);
                state.initial_rows = rows;
            }
            let item_template = Box::new(state.make_node(ViewNodeKind::RecordRow {
                title: format!("{{{{item.{title_field}}}}}"),
                subtitle: subtitle_field.map(|sf| format!("{{{{item.{sf}}}}}")),
                trailing: None,
                badge: None,
                tone: None,
                progress: None,
                on_tap: None,
                variant: Some(RecordRowVariant::List),
                card_layout: None,
            }));
            let empty_state = Box::new(state.make_node(ViewNodeKind::EmptyState {
                icon: Some("tray".to_string()),
                title: "No items yet".to_string(),
                subtitle: Some("Add an entry to populate this list.".to_string()),
                action: None,
                action_label: None,
                starter_prompts: None,
            }));
            vec![state.make_node(ViewNodeKind::List {
                data: format!("queries.{query_id}"),
                item_template,
                empty_state,
                on_delete: None,
                card_layout: None,
                sortable: false,
                sort_field: None,
                sortable_filter_state_key: None,
            })]
        }
        // Input controls are collected into a single Gate-2/4-valid Form at the end of lowering.
        "textfield" | "textinput" | "textarea" | "datetimeinput" => {
            let raw_id =
                resolve_string(comp.props.get("name"), dm).unwrap_or_else(|| comp.id.clone());
            let field_id = state.alloc_form_field_id(&raw_id);
            let label =
                resolve_string(comp.props.get("label"), dm).unwrap_or_else(|| field_id.clone());
            let placeholder = resolve_string(comp.props.get("placeholder"), dm);
            let required = resolve_bool(comp.props.get("required"), dm).unwrap_or(false);
            let input_type = resolve_string(
                comp.props
                    .get("textFieldType")
                    .or_else(|| comp.props.get("type")),
                dm,
            )
            .unwrap_or_default()
            .to_ascii_lowercase();
            let (field_type, input_style) = match (kind_lower.as_str(), input_type.as_str()) {
                ("datetimeinput", _) => (FieldType::Timestamp, FieldInputStyle::Auto),
                ("textarea", _) | (_, "longtext" | "multiline") => {
                    (FieldType::Text, FieldInputStyle::Multiline)
                }
                (_, "number" | "integer" | "decimal") => (FieldType::Number, FieldInputStyle::Auto),
                _ => (FieldType::Text, FieldInputStyle::Text),
            };
            let mut min = resolve_f64(comp.props.get("min"), dm);
            let mut max = resolve_f64(comp.props.get("max"), dm);
            if let (Some(lo), Some(hi)) = (min, max) {
                if lo > hi {
                    min = Some(hi);
                    max = Some(lo);
                }
            }
            let default = if field_type == FieldType::Number {
                resolve_f64(
                    comp.props
                        .get("value")
                        .or_else(|| comp.props.get("defaultValue")),
                    dm,
                )
                .map(HolmValue::Float)
            } else if field_type == FieldType::Text {
                resolve_string(
                    comp.props.get("text").or_else(|| comp.props.get("value")),
                    dm,
                )
                .filter(|s| !s.is_empty())
                .map(HolmValue::Text)
            } else {
                None
            };
            state.form_fields.push(FormFieldCollected {
                field_id,
                label,
                placeholder,
                field_spec: FieldSpec {
                    field_type,
                    required,
                    default,
                    min: if field_type == FieldType::Number {
                        min
                    } else {
                        None
                    },
                    max: if field_type == FieldType::Number {
                        max
                    } else {
                        None
                    },
                    enum_values: None,
                    enum_labels: None,
                    index_slot: None,
                    deprecated_at: None,
                    system: false,
                },
                input_style,
            });
            Vec::new()
        }
        "checkbox" | "switch" | "toggle" => {
            let raw_id =
                resolve_string(comp.props.get("name"), dm).unwrap_or_else(|| comp.id.clone());
            let field_id = state.alloc_form_field_id(&raw_id);
            let label =
                resolve_string(comp.props.get("label"), dm).unwrap_or_else(|| field_id.clone());
            let default_bool = resolve_bool(
                comp.props
                    .get("value")
                    .or_else(|| comp.props.get("checked")),
                dm,
            )
            .unwrap_or(false);
            state.form_fields.push(FormFieldCollected {
                field_id,
                label,
                placeholder: None,
                field_spec: FieldSpec {
                    field_type: FieldType::Bool,
                    required: false,
                    default: Some(HolmValue::Bool(default_bool)),
                    min: None,
                    max: None,
                    enum_values: None,
                    enum_labels: None,
                    index_slot: None,
                    deprecated_at: None,
                    system: false,
                },
                input_style: FieldInputStyle::Auto,
            });
            Vec::new()
        }
        "slider" | "numberinput" => {
            let raw_id =
                resolve_string(comp.props.get("name"), dm).unwrap_or_else(|| comp.id.clone());
            let field_id = state.alloc_form_field_id(&raw_id);
            let label =
                resolve_string(comp.props.get("label"), dm).unwrap_or_else(|| field_id.clone());
            let mut min = resolve_f64(
                comp.props.get("min").or_else(|| comp.props.get("minValue")),
                dm,
            );
            let mut max = resolve_f64(
                comp.props.get("max").or_else(|| comp.props.get("maxValue")),
                dm,
            );
            if let (Some(lo), Some(hi)) = (min, max) {
                if lo >= hi {
                    min = Some(lo);
                    max = Some(lo + 1.0);
                }
            }
            let default_num = resolve_f64(comp.props.get("value"), dm).or(min);
            state.form_fields.push(FormFieldCollected {
                field_id,
                label,
                placeholder: None,
                field_spec: FieldSpec {
                    field_type: FieldType::Number,
                    required: resolve_bool(comp.props.get("required"), dm).unwrap_or(false),
                    default: default_num.map(HolmValue::Float),
                    min,
                    max,
                    enum_values: None,
                    enum_labels: None,
                    index_slot: None,
                    deprecated_at: None,
                    system: false,
                },
                input_style: FieldInputStyle::Auto,
            });
            Vec::new()
        }
        "choicepicker" | "multiplechoice" | "select" | "dropdown" => {
            let raw_id =
                resolve_string(comp.props.get("name"), dm).unwrap_or_else(|| comp.id.clone());
            let field_id = state.alloc_form_field_id(&raw_id);
            let label =
                resolve_string(comp.props.get("label"), dm).unwrap_or_else(|| field_id.clone());
            let mut options = extract_choice_options(&comp.props, dm);
            if options.is_empty() {
                options.push(PanelFieldOption {
                    value: "default".to_string(),
                    label: "Default".to_string(),
                });
            }
            let mut enum_values = Vec::new();
            let mut enum_labels = BTreeMap::new();
            let mut seen = BTreeSet::new();
            for opt in options {
                if seen.insert(opt.value.clone()) {
                    enum_labels.insert(opt.value.clone(), opt.label);
                    enum_values.push(opt.value);
                }
            }
            let default_str = resolve_string(
                comp.props
                    .get("value")
                    .or_else(|| comp.props.get("selections")),
                dm,
            )
            .filter(|v| enum_values.contains(v))
            .or_else(|| enum_values.first().cloned());
            let style = if enum_values.len() <= 3 {
                FieldInputStyle::Segmented
            } else if enum_values.len() <= 7 {
                FieldInputStyle::Pills
            } else {
                FieldInputStyle::Dropdown
            };
            state.form_fields.push(FormFieldCollected {
                field_id,
                label,
                placeholder: None,
                field_spec: FieldSpec {
                    field_type: FieldType::Enum,
                    required: resolve_bool(comp.props.get("required"), dm).unwrap_or(false),
                    default: default_str.map(HolmValue::Text),
                    min: None,
                    max: None,
                    enum_values: Some(enum_values),
                    enum_labels: Some(enum_labels),
                    index_slot: None,
                    deprecated_at: None,
                    system: false,
                },
                input_style: style,
            });
            Vec::new()
        }
        "button" => {
            let mut label = resolve_string(
                comp.props.get("label").or_else(|| comp.props.get("text")),
                dm,
            );
            if label.is_none() {
                if let Some(child_id) = comp.props.get("child").and_then(Value::as_str) {
                    if let Some(child_comp) = surface.components.get(child_id) {
                        label = resolve_string(
                            child_comp
                                .props
                                .get("text")
                                .or_else(|| child_comp.props.get("label")),
                            dm,
                        );
                    }
                }
            }
            let label_str = label
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Submit".to_string());
            if state.form_submit_label.is_none() {
                state.form_submit_label = Some(label_str.clone());
            }
            // Emit standalone action button only when no form fields have been collected yet;
            // otherwise the button's label feeds the synthesized Form's submit_label cleanly.
            if !state.form_fields.is_empty() {
                return Vec::new();
            }
            let action_id = format!("a2ui_btn_{}", state.actions.len() + 1);
            state.actions.insert(
                action_id.clone(),
                ActionDef {
                    confirm: None,
                    steps: vec![ActionStep::Toast {
                        message: format!("Triggered: {label_str}"),
                        tone: Some(Tone::Positive),
                    }],
                },
            );
            vec![state.make_node(ViewNodeKind::Button {
                label: label_str,
                icon: None,
                style: Some(ButtonStyle::Primary),
                shortcut: None,
                disabled: None,
                action: ActionBinding {
                    action: action_id,
                    params: BTreeMap::new(),
                },
            })]
        }
        "code_diff" | "codediff" | "diff" => {
            state.has_v1_1_node = true;
            let title = resolve_string(comp.props.get("title"), dm);
            let file_path = resolve_string(
                comp.props
                    .get("filePath")
                    .or_else(|| comp.props.get("file_path")),
                dm,
            );
            let language = resolve_string(comp.props.get("language"), dm);
            let view_mode = resolve_string(
                comp.props
                    .get("viewMode")
                    .or_else(|| comp.props.get("view_mode")),
                dm,
            );
            let diff_text = resolve_string(
                comp.props
                    .get("diff")
                    .or_else(|| comp.props.get("diffText"))
                    .or_else(|| comp.props.get("diff_text")),
                dm,
            );
            let before_text = resolve_string(
                comp.props
                    .get("before")
                    .or_else(|| comp.props.get("beforeText"))
                    .or_else(|| comp.props.get("before_text")),
                dm,
            );
            let after_text = resolve_string(
                comp.props
                    .get("after")
                    .or_else(|| comp.props.get("afterText"))
                    .or_else(|| comp.props.get("after_text")),
                dm,
            );
            let max_lines = comp
                .props
                .get("maxLines")
                .or_else(|| comp.props.get("max_lines"))
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v.clamp(1, 400)).ok());
            vec![state.make_node(ViewNodeKind::CodeDiff {
                title,
                file_path,
                language,
                view_mode,
                source_query: None,
                diff_text,
                before_text,
                after_text,
                diff_field: None,
                before_field: None,
                after_field: None,
                file_path_field: None,
                language_field: None,
                max_lines,
                empty_message: None,
            })]
        }
        "log_stream" | "logstream" | "logs" => {
            state.has_v1_1_node = true;
            let title = resolve_string(comp.props.get("title"), dm);
            let entries = extract_a2ui_log_entries(&comp.props, dm);
            let raw_log = resolve_string(
                comp.props
                    .get("rawLog")
                    .or_else(|| comp.props.get("raw_log"))
                    .or_else(|| comp.props.get("text")),
                dm,
            );
            let default_collapsed = comp
                .props
                .get("defaultCollapsed")
                .or_else(|| comp.props.get("default_collapsed"))
                .and_then(Value::as_bool);
            let show_level_filter = comp
                .props
                .get("showLevelFilter")
                .or_else(|| comp.props.get("show_level_filter"))
                .and_then(Value::as_bool);
            let max_lines = comp
                .props
                .get("maxLines")
                .or_else(|| comp.props.get("max_lines"))
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v.clamp(1, 500)).ok());
            vec![state.make_node(ViewNodeKind::LogStream {
                title,
                source_query: None,
                entries,
                raw_log,
                log_field: None,
                timestamp_field: None,
                level_field: None,
                group_field: None,
                message_field: None,
                detail_field: None,
                default_collapsed,
                show_level_filter,
                max_lines,
                empty_message: None,
            })]
        }
        "json_tree" | "jsontree" | "jsonviewer" | "tree" => {
            state.has_v1_1_node = true;
            let title = resolve_string(comp.props.get("title"), dm);
            let json_text = extract_a2ui_json_text(&comp.props, dm);
            let initial_expand_depth = comp
                .props
                .get("initialExpandDepth")
                .or_else(|| comp.props.get("initial_expand_depth"))
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v.min(6)).ok());
            let searchable = comp.props.get("searchable").and_then(Value::as_bool);
            let max_nodes = comp
                .props
                .get("maxNodes")
                .or_else(|| comp.props.get("max_nodes"))
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v.clamp(1, 500)).ok());
            vec![state.make_node(ViewNodeKind::JsonTree {
                title,
                source_query: None,
                json_field: None,
                json_text,
                initial_expand_depth,
                searchable,
                max_nodes,
                empty_message: None,
            })]
        }
        "artifact_canvas" | "artifactcanvas" | "visual_proof" | "visualproof" | "image_proof" => {
            state.has_v1_2_node = true;
            let title = resolve_string(comp.props.get("title"), dm);
            let spec = extract_a2ui_artifact_canvas_spec(&comp.props, dm);
            vec![state.make_node(ViewNodeKind::ArtifactCanvas {
                title,
                mode: spec.mode,
                items: spec.items,
                checks: spec.checks,
                allow_pin_annotations: spec.allow_pin_annotations,
                empty_message: None,
            })]
        }
        "node_graph" | "nodegraph" | "system_map" | "systemmap" | "dag" => {
            state.has_v1_2_node = true;
            let title = resolve_string(comp.props.get("title"), dm);
            let spec = extract_a2ui_node_graph_spec(&comp.props, dm);
            vec![state.make_node(ViewNodeKind::NodeGraph {
                title,
                layout: spec.layout,
                direction: spec.direction,
                nodes: spec.nodes,
                edges: spec.edges,
                selectable: spec.selectable,
                empty_message: None,
            })]
        }
        "interval_track" | "intervaltrack" | "span_waterfall" | "spanwaterfall" | "waterfall"
        | "gantt" => {
            state.has_v1_2_node = true;
            let title = resolve_string(comp.props.get("title"), dm);
            let spec = extract_a2ui_interval_track_spec(&comp.props, dm);
            vec![state.make_node(ViewNodeKind::IntervalTrack {
                title,
                mode: spec.mode,
                total_ms: spec.total_ms,
                unit_label: spec.unit_label,
                intervals: spec.intervals,
                empty_message: None,
            })]
        }
        "divider" | "spacer" => {
            // Skipped cleanly — Section boundaries handle visual separation.
            Vec::new()
        }
        "image" => {
            state.degraded.push(format!("Image({})", comp.id));
            Vec::new()
        }
        _ => {
            state.degraded.push(format!("{}({})", comp.kind, comp.id));
            Vec::new()
        }
    }
}

fn extract_a2ui_artifact_canvas_spec(
    props: &Map<String, Value>,
    dm: &Map<String, Value>,
) -> PanelArtifactCanvasSpec {
    let mode = resolve_string(props.get("mode"), dm);
    let allow_pin_annotations = props
        .get("allowPinAnnotations")
        .or_else(|| props.get("allow_pin_annotations"))
        .and_then(Value::as_bool);
    let items = props
        .get("items")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .take(8)
                .filter_map(|v| serde_json::from_value::<ArtifactCanvasItem>(v.clone()).ok())
                .collect()
        })
        .unwrap_or_default();
    let checks = props
        .get("checks")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .take(12)
                .filter_map(|v| serde_json::from_value::<ArtifactCheckItem>(v.clone()).ok())
                .collect()
        })
        .unwrap_or_default();
    PanelArtifactCanvasSpec {
        mode,
        items,
        checks,
        allow_pin_annotations,
    }
}

fn extract_a2ui_node_graph_spec(
    props: &Map<String, Value>,
    dm: &Map<String, Value>,
) -> PanelNodeGraphSpec {
    let layout = resolve_string(props.get("layout"), dm);
    let direction = resolve_string(props.get("direction"), dm);
    let selectable = props.get("selectable").and_then(Value::as_bool);
    let nodes = props
        .get("nodes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .take(24)
                .filter_map(|v| serde_json::from_value::<NodeGraphNode>(v.clone()).ok())
                .collect()
        })
        .unwrap_or_default();
    let edges = props
        .get("edges")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .take(48)
                .filter_map(|v| serde_json::from_value::<NodeGraphEdge>(v.clone()).ok())
                .collect()
        })
        .unwrap_or_default();
    PanelNodeGraphSpec {
        layout,
        direction,
        nodes,
        edges,
        selectable,
    }
}

fn extract_a2ui_interval_track_spec(
    props: &Map<String, Value>,
    dm: &Map<String, Value>,
) -> PanelIntervalTrackSpec {
    let mode = resolve_string(props.get("mode"), dm);
    let total_ms = props
        .get("totalMs")
        .or_else(|| props.get("total_ms"))
        .and_then(Value::as_u64);
    let unit_label = resolve_string(
        props.get("unitLabel").or_else(|| props.get("unit_label")),
        dm,
    );
    let intervals = props
        .get("intervals")
        .or_else(|| props.get("spans"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .take(60)
                .filter_map(|v| serde_json::from_value::<IntervalTrackEntry>(v.clone()).ok())
                .collect()
        })
        .unwrap_or_default();
    PanelIntervalTrackSpec {
        mode,
        total_ms,
        unit_label,
        intervals,
    }
}

fn extract_a2ui_choice_cards_spec(
    props: &Map<String, Value>,
    dm: &Map<String, Value>,
) -> PanelChoiceCardsSpec {
    let selection_mode = resolve_string(
        props
            .get("selectionMode")
            .or_else(|| props.get("selection_mode")),
        dm,
    );
    let options = props
        .get("options")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .take(6)
                .filter_map(|v| serde_json::from_value::<PanelChoiceCardOption>(v.clone()).ok())
                .collect()
        })
        .unwrap_or_default();
    let allow_custom = props
        .get("allowCustom")
        .or_else(|| props.get("allow_custom"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let custom_label = resolve_string(
        props
            .get("customLabel")
            .or_else(|| props.get("custom_label")),
        dm,
    )
    .map(|s| truncate_chars(&s, 80));
    let custom_placeholder = resolve_string(
        props
            .get("customPlaceholder")
            .or_else(|| props.get("custom_placeholder")),
        dm,
    )
    .map(|s| truncate_chars(&s, 160));
    PanelChoiceCardsSpec {
        selection_mode,
        options,
        allow_custom,
        custom_label,
        custom_placeholder,
    }
}

fn extract_a2ui_log_entries(
    props: &Map<String, Value>,
    dm: &Map<String, Value>,
) -> Vec<LogStreamStaticEntry> {
    let Some(arr) = props.get("entries").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr.iter().take(200) {
        if let Some(s) = item.as_str() {
            if !s.trim().is_empty() {
                out.push(LogStreamStaticEntry {
                    timestamp: None,
                    level: None,
                    group: None,
                    message: truncate_chars(s, 1024),
                    detail: None,
                });
            }
        } else if let Some(obj) = item.as_object() {
            let Some(msg) = resolve_string(obj.get("message").or_else(|| obj.get("text")), dm)
            else {
                continue;
            };
            out.push(LogStreamStaticEntry {
                timestamp: resolve_string(obj.get("timestamp").or_else(|| obj.get("ts")), dm)
                    .map(|s| truncate_chars(&s, 64)),
                level: resolve_string(obj.get("level"), dm).map(|s| truncate_chars(&s, 32)),
                group: resolve_string(obj.get("group"), dm).map(|s| truncate_chars(&s, 128)),
                message: truncate_chars(&msg, 1024),
                detail: resolve_string(obj.get("detail"), dm).map(|s| truncate_chars(&s, 2048)),
            });
        }
    }
    out
}

fn extract_a2ui_json_text(props: &Map<String, Value>, dm: &Map<String, Value>) -> Option<String> {
    let raw = props
        .get("json")
        .or_else(|| props.get("jsonText"))
        .or_else(|| props.get("json_text"))
        .or_else(|| props.get("data"))?;
    let resolved = resolve_bound_value(Some(raw), dm).unwrap_or_else(|| raw.clone());
    match resolved {
        Value::String(s) => Some(s),
        Value::Object(_) | Value::Array(_) => serde_json::to_string_pretty(&resolved).ok(),
        _ => None,
    }
}

/// Lowers an A2UI v0.8 / v0.9 / v1.0 surface JSON payload into a canonical `Holm IR`
/// [`IslandIr`] using strictly the closed [`ViewNodeKind`] variants and honoring Gate 1–4.
pub fn lower_a2ui_to_island_ir(
    input: &Value,
    options: &A2uiIslandOptions,
) -> Result<A2uiIslandLowering, A2uiError> {
    let surface = parse_a2ui_surface(input)?;
    let root = surface
        .root_id
        .as_deref()
        .ok_or_else(|| A2uiError::InvalidInput("A2UI surface has no root component".to_string()))?;

    let mut path = HashSet::new();
    validate_graph_acyclic_and_bounded(&surface, root, 1, &mut path)?;

    let raw_id = options
        .island_id
        .as_deref()
        .or(surface.surface_id.as_deref())
        .ok_or_else(|| {
            A2uiError::InvalidIslandId(
                "provide explicit island_id or non-empty A2UI surfaceId".to_string(),
            )
        })?;
    let island_id = slugify_island_id(raw_id)?;

    let mut state = IslandLoweringState::new();
    let mut page_children = lower_component_to_nodes(&surface, root, 1, &mut state);

    // If any input fields were lowered, synthesize a single Gate 2/3/4-valid EntitySpec,
    // ActionDef, and Form(mode: Create) containing ALL FieldInput nodes.
    if !state.form_fields.is_empty() {
        let entity_name = "a2ui_entry".to_string();
        let action_name = "submit_a2ui_entry".to_string();

        let mut entity_fields: BTreeMap<String, FieldSpec> = BTreeMap::new();
        let mut insert_data: BTreeMap<String, String> = BTreeMap::new();
        let mut form_children: Vec<ViewNode> = Vec::new();

        let collected = std::mem::take(&mut state.form_fields);
        let mut assigned_text_slot = false;
        let mut assigned_num_slot = false;
        let mut assigned_ts_slot = false;

        for mut item in collected {
            match item.field_spec.field_type {
                FieldType::Text | FieldType::Enum if !assigned_text_slot => {
                    item.field_spec.index_slot = Some(IndexSlot::Text1);
                    assigned_text_slot = true;
                }
                FieldType::Number if !assigned_num_slot => {
                    item.field_spec.index_slot = Some(IndexSlot::Num1);
                    assigned_num_slot = true;
                }
                FieldType::Timestamp if !assigned_ts_slot => {
                    item.field_spec.index_slot = Some(IndexSlot::Ts1);
                    assigned_ts_slot = true;
                }
                _ => {}
            }
            insert_data.insert(item.field_id.clone(), format!("form.{}", item.field_id));
            entity_fields.insert(item.field_id.clone(), item.field_spec);
            form_children.push(state.make_node(ViewNodeKind::FieldInput {
                field: item.field_id,
                label: item.label,
                placeholder: item.placeholder,
                input_style: item.input_style,
                role: FieldInputRole::Default,
            }));
        }

        state.entities.insert(
            entity_name.clone(),
            EntitySpec {
                label: Some("Entry".to_string()),
                fields: entity_fields,
            },
        );
        state.actions.insert(
            action_name.clone(),
            ActionDef {
                confirm: None,
                steps: vec![
                    ActionStep::InsertRecord {
                        entity: entity_name.clone(),
                        data: insert_data,
                    },
                    ActionStep::Toast {
                        message: "Saved".to_string(),
                        tone: Some(Tone::Positive),
                    },
                ],
            },
        );

        let form_node = state.make_node(ViewNodeKind::Form {
            entity: entity_name,
            mode: FormMode::Create,
            record_id: None,
            submit_action: action_name,
            submit_label: Some(
                state
                    .form_submit_label
                    .clone()
                    .unwrap_or_else(|| "Save".to_string()),
            ),
            children: form_children,
            presentation: FormPresentation::Compact,
            collapsible: false,
            trigger_label: None,
            ai_assist_label: None,
            sample_prompts: None,
        });
        let section_node = state.make_node(ViewNodeKind::Section {
            title: Some("Form".to_string()),
            subtitle: None,
            variant: Some(SectionVariant::Card),
            children: vec![form_node],
        });
        page_children.push(section_node);
    }

    // Ensure non-empty Page.children (Gate 4: `empty_page_children`).
    if page_children.is_empty() {
        page_children.push(state.make_node(ViewNodeKind::EmptyState {
            icon: Some("sparkles".to_string()),
            title: "Ready".to_string(),
            subtitle: Some("Imported from A2UI surface.".to_string()),
            action: None,
            action_label: None,
            starter_prompts: None,
        }));
    }

    let name = options
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or(state.title.clone())
        .unwrap_or_else(|| island_id.replace('_', " "));

    let page_node = ViewNode {
        id: "home".to_string(),
        column: None,
        node_style: None,
        tone_expr: None,
        cross_filter: None,
        kind: ViewNodeKind::Page {
            title: name.clone(),
            subtitle: state.subtitle.clone(),
            desktop_layout: None,
            archetype: Some(PageArchetype::HeroCockpit),
            layout_explicit: false,
            toolbar: Vec::new(),
            children: page_children,
        },
    };

    let mut views = BTreeMap::new();
    views.insert("home".to_string(), page_node);

    let ir_version = if state.has_v1_2_node {
        IR_VERSION_V1_2
    } else if state.has_v1_1_node {
        IR_VERSION_V1_1
    } else {
        IR_VERSION_V1_0
    };

    let ir = IslandIr {
        ir_version: ir_version.to_string(),
        meta: IslandMeta {
            island_id,
            name,
            description: options
                .description
                .clone()
                .or_else(|| Some("Lowered from A2UI surface".to_string())),
            icon: normalize_icon(options.icon.as_deref()),
            accent: normalize_accent(options.accent.as_deref()),
            capabilities: Vec::new(),
            cover_attachment_id: None,
        },
        schema: SchemaSpec {
            entities: state.entities,
        },
        state: state.state_fields,
        queries: state.queries,
        views,
        actions: state.actions,
        integrations: None,
        theme: None,
        reminders: Vec::new(),
    };

    Ok(A2uiIslandLowering {
        ir,
        degraded_components: state.degraded,
        list_entity: state.list_entity,
        initial_rows: state.initial_rows,
    })
}
