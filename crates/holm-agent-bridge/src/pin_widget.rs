//! Ask -> Pin to Island mini-widgets (Design v2 §6.1).
//!
//! Pure, deterministic, zero-network builder turning an inline agent chat widget
//! (`MiniWidgetPayload`) into a validated `PatchBundle` using `PatchOp::UiInsertNode`
//! (and optional `PatchOp::QueryUpsert`) ready for Gate 1-4 + `dry_run_preview` sandbox preview.

use std::collections::BTreeSet;

use holm_ir::{
    apply_patch_bundle, IslandIr, PatchBundle, PatchOp, PositionAnchor, QuerySpec, ViewNode,
};
use holm_runtime::dry_run_preview::{run_dry_run_preview, DryRunPreviewReport};
use holm_storage::HolmStorage;
use holm_validator::{validate_candidate, ValidationReport};
use serde::{Deserialize, Serialize};

/// Hard serialized size limit for `agent_messages.ui_meta_json` holding a mini-widget.
pub const MAX_MINI_WIDGET_UI_META_BYTES: usize = 65_536;

/// Supported inline mini-widget kinds rendered inside agent chat bubbles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MiniWidgetKind {
    MetricCard,
    VisualPlot,
    ProgressBar,
}

/// Declarative mini-widget payload stored inside `agent_messages.ui_meta_json`
/// (must stay `< 65_536 B`, zero `attachment_id`, zero base64).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MiniWidgetPayload {
    pub widget_kind: MiniWidgetKind,
    pub target_island_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_query_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_query: Option<QuerySpec>,
    pub preview_node: ViewNode,
    pub pin_node: ViewNode,
    /// Structured source/value provenance for every grounded metric in the card.
    ///
    /// This is what a confirmed pin persists to `agent_messages.ui_meta_json`
    /// and what the formal SQLite readback asserts against the rendered node
    /// values. It is populated by the production `prepare_pin_mini_widget`
    /// tool from [`crate::aggregate_query::execute_spec`]; callers building a
    /// payload by hand may leave it empty (serde default on the wire).
    #[serde(default)]
    pub provenance: Vec<WidgetMetricProvenance>,
}

/// One independently computed metric source behind a mini-widget card.
///
/// Every numeric `value` here is produced by the shared aggregate/calendar core
/// against real SQLite rows — never a placeholder. `window`/`ts_min`/`ts_max`
/// record the exact effective window so an independent reviewer can recompute
/// the number from the seeded records.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WidgetMetricProvenance {
    pub label: String,
    /// Canonical display number produced by `format_metric_number` (no unit).
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    pub island_id: String,
    pub entity: String,
    pub fn_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    pub window: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ts_min: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ts_max: Option<i64>,
    pub matched_rows: usize,
}

/// Result of preparing and validating a pin-to-island patch against live storage without committing.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedPinWidget {
    pub bundle: PatchBundle,
    pub candidate_ir: IslandIr,
    pub validation: ValidationReport,
    pub dry_run: DryRunPreviewReport,
}

fn contains_hex64_token(raw: &str) -> bool {
    raw.split(|c: char| !c.is_ascii_hexdigit())
        .any(|tok| tok.len() == 64 && tok.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Validates that `payload` obeys all `ui_meta_json` privacy and size invariants:
/// - `< 65_536` serialized bytes
/// - zero `data:image/` or `;base64,` payloads
/// - zero 64-hex attachment IDs
/// - non-empty `target_island_id`, `title`, `preview_node.id`, `pin_node.id`
pub fn validate_mini_widget_payload(payload: &MiniWidgetPayload) -> Result<String, String> {
    if payload.target_island_id.trim().is_empty() {
        return Err("target_island_id must not be empty".to_string());
    }
    if payload.title.trim().is_empty() {
        return Err("mini widget title must not be empty".to_string());
    }
    if payload.preview_node.id.trim().is_empty() || payload.pin_node.id.trim().is_empty() {
        return Err("mini widget node IDs must not be empty".to_string());
    }
    match (&payload.suggested_query_id, &payload.suggested_query) {
        (Some(qid), Some(spec)) => {
            if qid.trim().is_empty() {
                return Err("suggested_query_id must not be empty".to_string());
            }
            if spec.entity.trim().is_empty() {
                return Err("suggested_query.entity must not be empty".to_string());
            }
        }
        (None, Some(_)) => {
            return Err(
                "suggested_query_id is required when suggested_query is provided".to_string(),
            );
        }
        _ => {}
    }

    let json = serde_json::to_string(payload)
        .map_err(|e| format!("failed to serialize mini widget payload: {e}"))?;
    if json.len() >= MAX_MINI_WIDGET_UI_META_BYTES {
        return Err(format!(
            "mini widget ui_meta_json must be < {MAX_MINI_WIDGET_UI_META_BYTES} bytes (got {})",
            json.len()
        ));
    }
    let lower = json.to_ascii_lowercase();
    if lower.contains("data:image/") || lower.contains(";base64,") {
        return Err("mini widget payload must not contain base64 or image data URIs".to_string());
    }
    if contains_hex64_token(&json) {
        return Err("mini widget payload must not contain 64-hex attachment IDs".to_string());
    }
    Ok(json)
}

/// Serializes and validates `payload` for direct persistence inside `agent_messages.ui_meta_json`.
pub fn build_mini_widget_ui_meta_json(payload: &MiniWidgetPayload) -> Result<String, String> {
    validate_mini_widget_payload(payload)
}

/// Builds a deterministic `PatchBundle` (using `PatchOp::UiInsertNode`, plus `PatchOp::QueryUpsert`
/// when a new query is supplied) to pin `payload` onto `island_id`'s home view.
pub fn prepare_pin_mini_widget(
    island_id: &str,
    payload: &MiniWidgetPayload,
) -> Result<PatchBundle, String> {
    prepare_pin_mini_widget_targeting(island_id, "home", "home_page", payload, None)
}

fn prepare_pin_mini_widget_targeting(
    island_id: &str,
    view_id: &str,
    parent_id: &str,
    payload: &MiniWidgetPayload,
    existing_node_ids: Option<&BTreeSet<String>>,
) -> Result<PatchBundle, String> {
    let trimmed_island = island_id.trim();
    if trimmed_island.is_empty() {
        return Err("island_id must not be empty".to_string());
    }
    if trimmed_island != payload.target_island_id.trim() {
        return Err(format!(
            "island_id mismatch: got '{trimmed_island}', payload targets '{}'",
            payload.target_island_id
        ));
    }
    let _ = validate_mini_widget_payload(payload)?;

    let mut ops = Vec::with_capacity(2);
    if let (Some(query_id), Some(spec)) = (&payload.suggested_query_id, &payload.suggested_query) {
        ops.push(PatchOp::QueryUpsert {
            query_id: query_id.clone(),
            spec: spec.clone(),
        });
    }

    let mut pin_node = payload.pin_node.clone();
    if let Some(existing) = existing_node_ids {
        let mut occupied = existing.clone();
        dedup_node_ids_recursive(&mut pin_node, &mut occupied);
    }

    ops.push(PatchOp::UiInsertNode {
        view_id: view_id.to_string(),
        parent_id: parent_id.to_string(),
        slot: None,
        anchor: PositionAnchor::Append,
        node: pin_node,
    });

    Ok(PatchBundle {
        summary: format!("钉到首页：{}", payload.title.trim()),
        ops,
    })
}

fn dedup_node_ids_recursive(node: &mut ViewNode, occupied: &mut BTreeSet<String>) {
    if occupied.contains(&node.id) {
        let base = node.id.clone();
        let mut n = 2u32;
        loop {
            let candidate = format!("{base}_{n}");
            if !occupied.contains(&candidate) {
                node.id = candidate;
                break;
            }
            n += 1;
        }
    }
    occupied.insert(node.id.clone());

    use holm_ir::ViewNodeKind;
    match &mut node.kind {
        ViewNodeKind::Page {
            toolbar, children, ..
        } => {
            for child in toolbar.iter_mut().chain(children.iter_mut()) {
                dedup_node_ids_recursive(child, occupied);
            }
        }
        ViewNodeKind::Section { children, .. }
        | ViewNodeKind::VStack { children, .. }
        | ViewNodeKind::HStack { children, .. }
        | ViewNodeKind::MetricGrid { children, .. }
        | ViewNodeKind::Form { children, .. }
        | ViewNodeKind::LayoutFrame { children, .. } => {
            for child in children.iter_mut() {
                dedup_node_ids_recursive(child, occupied);
            }
        }
        ViewNodeKind::ActionChips {
            children,
            custom_form,
            ..
        } => {
            for child in children.iter_mut() {
                dedup_node_ids_recursive(child, occupied);
            }
            if let Some(form) = custom_form.as_deref_mut() {
                dedup_node_ids_recursive(form, occupied);
            }
        }
        ViewNodeKind::List {
            item_template,
            empty_state,
            ..
        } => {
            dedup_node_ids_recursive(item_template.as_mut(), occupied);
            dedup_node_ids_recursive(empty_state.as_mut(), occupied);
        }
        ViewNodeKind::Timeline {
            empty_state: Some(empty),
            ..
        }
        | ViewNodeKind::CoverShelf {
            empty_state: Some(empty),
            ..
        }
        | ViewNodeKind::MediaGallery {
            empty_state: Some(empty),
            ..
        } => {
            dedup_node_ids_recursive(empty.as_mut(), occupied);
        }
        _ => {}
    }
}

fn collect_node_ids(node: &ViewNode, out: &mut BTreeSet<String>) {
    out.insert(node.id.clone());
    for (_, child) in node.all_child_nodes() {
        collect_node_ids(child, out);
    }
}

/// Builds a pin-to-island `PatchBundle` against a real stored island, applies it in memory,
/// runs `holm-validator` Gates 1–4, and executes read-only `dry_run_preview` (zero SQLite writes).
pub fn prepare_pin_mini_widget_checked(
    storage: &HolmStorage,
    island_id: &str,
    payload: &MiniWidgetPayload,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<PreparedPinWidget, String> {
    let rev = storage
        .get_head_revision(island_id)
        .map_err(|e| format!("failed to load island '{island_id}': {e}"))?;
    let base_ir: IslandIr = serde_json::from_str(&rev.ir_json)
        .map_err(|e| format!("failed to parse head IR for '{island_id}': {e}"))?;

    let (view_id, root_node) = base_ir
        .views
        .get_key_value("home")
        .or_else(|| base_ir.views.iter().next())
        .ok_or_else(|| format!("island '{island_id}' has no views"))?;
    let parent_id = root_node.id.clone();

    let mut existing_ids = BTreeSet::new();
    for v in base_ir.views.values() {
        collect_node_ids(v, &mut existing_ids);
    }

    let bundle = prepare_pin_mini_widget_targeting(
        island_id,
        view_id,
        &parent_id,
        payload,
        Some(&existing_ids),
    )?;
    let candidate_ir = apply_patch_bundle(&base_ir, &bundle)
        .map_err(|e| format!("apply_patch_bundle failed: {e:?}"))?;
    let validation = validate_candidate(
        Some(&base_ir),
        &candidate_ir,
        Some(storage),
        now_ms,
        tz_offset_secs,
    );
    if !validation.is_valid() {
        return Err(format!(
            "pin widget failed Gate 1-4 validation: {:?}",
            validation.errors
        ));
    }
    let dry_run = run_dry_run_preview(storage, island_id, &candidate_ir, now_ms, tz_offset_secs)
        .map_err(|e| format!("dry_run_preview failed: {e}"))?;

    Ok(PreparedPinWidget {
        bundle,
        candidate_ir,
        validation,
        dry_run,
    })
}
