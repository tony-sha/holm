use crate::ir::{
    ActionDef, ContainerSlot, EntitySpec, FieldSpec, IslandIr, IslandMeta, QuerySpec,
    StateFieldSpec, ThemeSpec, ViewNode, ViewNodeKind,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet};
use thiserror::Error;

/// Anchor used by [`PatchOp::UiInsertNode`] and [`PatchOp::UiMoveNode`] instead of fragile array indices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "position", rename_all = "snake_case")]
pub enum PositionAnchor {
    Prepend,
    Append,
    Before { sibling_id: String },
    After { sibling_id: String },
}

/// Typed, anti-fragile patch operations targeting an [`IslandIr`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum PatchOp {
    #[serde(rename = "ui.insert_node")]
    UiInsertNode {
        view_id: String,
        parent_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slot: Option<ContainerSlot>,
        anchor: PositionAnchor,
        node: ViewNode,
    },
    #[serde(rename = "ui.update_node")]
    UiUpdateNode {
        view_id: String,
        node_id: String,
        props_patch: Map<String, Value>,
    },
    #[serde(rename = "ui.move_node")]
    UiMoveNode {
        view_id: String,
        node_id: String,
        target_parent_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slot: Option<ContainerSlot>,
        anchor: PositionAnchor,
    },
    #[serde(rename = "ui.replace_node")]
    UiReplaceNode {
        view_id: String,
        node_id: String,
        new_node: ViewNode,
    },
    #[serde(rename = "ui.remove_node")]
    UiRemoveNode { view_id: String, node_id: String },
    #[serde(rename = "schema.add_entity")]
    SchemaAddEntity { entity: String, spec: EntitySpec },
    #[serde(rename = "schema.add_field")]
    SchemaAddField {
        entity: String,
        field: String,
        spec: FieldSpec,
    },
    #[serde(rename = "schema.deprecate_field")]
    SchemaDeprecateField {
        entity: String,
        field: String,
        deprecated_at: i64,
    },
    #[serde(rename = "state.upsert")]
    StateUpsert { key: String, spec: StateFieldSpec },
    #[serde(rename = "state.remove")]
    StateRemove { key: String },
    #[serde(rename = "query.upsert")]
    QueryUpsert { query_id: String, spec: QuerySpec },
    #[serde(rename = "query.remove")]
    QueryRemove { query_id: String },
    #[serde(rename = "action.upsert")]
    ActionUpsert { action_id: String, def: ActionDef },
    #[serde(rename = "action.remove")]
    ActionRemove { action_id: String },
    #[serde(rename = "meta.update")]
    MetaUpdate { patch: Map<String, Value> },
    #[serde(rename = "theme.update")]
    ThemeUpdate { patch: Map<String, Value> },
}

/// Atomic patch bundle produced by the Shaper Agent for L1/L2 modifications.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PatchBundle {
    pub summary: String,
    pub ops: Vec<PatchOp>,
}

/// Clickable alternative prompt suggested when a user request falls outside Holm's local sandbox.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnsupportedAlternative {
    pub label: String,
    pub prompt: String,
}

/// Structured response returned when a user request exceeds Holm's offline native sandbox.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnsupportedCapability {
    pub reason: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternatives: Vec<UnsupportedAlternative>,
}

/// Unified Shaper output covering incremental patches (L1/L2), new island creation (L3),
/// and structured out-of-sandbox capability boundary notices.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum ShapeOutput {
    Patch(PatchBundle),
    CreateIsland(IslandIr),
    Unsupported(UnsupportedCapability),
}

/// Structured error code emitted when applying a [`PatchBundle`] fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PatchErrorCode {
    ViewNotFound,
    NodeNotFound,
    ParentNotFound,
    SiblingNotFound,
    DuplicateNodeId,
    InvalidAnchor,
    InvalidSlot,
    InvalidMoveTarget,
    CannotRemoveRoot,
    CannotRemoveLastPageChild,
    ForbiddenPatchField,
    PatchDeserializationFailed,
    EntityAlreadyExists,
    EntityNotFound,
    FieldAlreadyExists,
    FieldNotFound,
    StateNotFound,
    QueryNotFound,
    ActionNotFound,
    CycleInViewOps,
}

/// Structured diagnostic returned by [`apply_patch_bundle`] without panicking.
#[derive(Debug, Clone, PartialEq, Eq, Error, Serialize, Deserialize)]
#[error("[{code:?}] at '{path}': {message}")]
pub struct PatchDiagnostic {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op_index: Option<usize>,
    pub code: PatchErrorCode,
    pub path: String,
    pub message: String,
}

impl PatchDiagnostic {
    fn new(
        op_index: Option<usize>,
        code: PatchErrorCode,
        path: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            op_index,
            code,
            path: path.into(),
            message: message.into(),
        }
    }
}

const FORBIDDEN_UI_PATCH_FIELDS: &[&str] = &[
    "id",
    "type",
    "children",
    "toolbar",
    "item_template",
    "empty_state",
];

/// Applies a [`PatchBundle`] atomically to a cloned [`IslandIr`].
///
/// Operations are executed in two-level topological order:
/// 1. Segment order: `meta -> schema -> state -> queries -> actions -> views`.
/// 2. Within `views`, operations are topologically sorted along `parent_id`/`sibling_id`/`node_id` dependencies.
pub fn apply_patch_bundle(
    ir: &IslandIr,
    bundle: &PatchBundle,
) -> Result<IslandIr, Vec<PatchDiagnostic>> {
    let mut candidate = ir.clone();
    let mut diagnostics = Vec::new();

    let mut meta_ops = Vec::new();
    let mut theme_ops = Vec::new();
    let mut schema_entity_ops = Vec::new();
    let mut schema_field_ops = Vec::new();
    let mut state_ops = Vec::new();
    let mut query_ops = Vec::new();
    let mut action_ops = Vec::new();
    let mut view_ops = Vec::new();

    for (idx, op) in bundle.ops.iter().enumerate() {
        match op {
            PatchOp::MetaUpdate { .. } => meta_ops.push((idx, op)),
            PatchOp::ThemeUpdate { .. } => theme_ops.push((idx, op)),
            PatchOp::SchemaAddEntity { .. } => schema_entity_ops.push((idx, op)),
            PatchOp::SchemaAddField { .. } | PatchOp::SchemaDeprecateField { .. } => {
                schema_field_ops.push((idx, op))
            }
            PatchOp::StateUpsert { .. } | PatchOp::StateRemove { .. } => state_ops.push((idx, op)),
            PatchOp::QueryUpsert { .. } | PatchOp::QueryRemove { .. } => query_ops.push((idx, op)),
            PatchOp::ActionUpsert { .. } | PatchOp::ActionRemove { .. } => {
                action_ops.push((idx, op))
            }
            PatchOp::UiInsertNode { .. }
            | PatchOp::UiUpdateNode { .. }
            | PatchOp::UiMoveNode { .. }
            | PatchOp::UiReplaceNode { .. }
            | PatchOp::UiRemoveNode { .. } => view_ops.push((idx, op)),
        }
    }

    for (idx, op) in meta_ops {
        if let Err(diag) = apply_meta_op(&mut candidate, idx, op) {
            diagnostics.push(diag);
        }
    }

    for (idx, op) in theme_ops {
        if let Err(diag) = apply_theme_op(&mut candidate, idx, op) {
            diagnostics.push(diag);
        }
    }

    for (idx, op) in schema_entity_ops.into_iter().chain(schema_field_ops) {
        if let Err(diag) = apply_schema_op(&mut candidate, idx, op) {
            diagnostics.push(diag);
        }
    }

    for (idx, op) in state_ops {
        if let Err(diag) = apply_state_op(&mut candidate, idx, op) {
            diagnostics.push(diag);
        }
    }

    for (idx, op) in query_ops {
        if let Err(diag) = apply_query_op(&mut candidate, idx, op) {
            diagnostics.push(diag);
        }
    }

    for (idx, op) in action_ops {
        if let Err(diag) = apply_action_op(&mut candidate, idx, op) {
            diagnostics.push(diag);
        }
    }

    match sort_view_ops(&candidate.views, &view_ops) {
        Ok(sorted_view_ops) => {
            for (idx, op) in sorted_view_ops {
                if let Err(diag) = apply_view_op(&mut candidate, idx, op) {
                    diagnostics.push(diag);
                }
            }
        }
        Err(diag) => diagnostics.push(diag),
    }

    if diagnostics.is_empty() {
        Ok(candidate)
    } else {
        Err(diagnostics)
    }
}

/// Applies RFC 7396 JSON Merge Patch onto `target`.
fn rfc7396_merge_patch(target: Value, patch: Value) -> Value {
    match patch {
        Value::Object(patch_map) => {
            let mut target_map = match target {
                Value::Object(map) => map,
                _ => Map::new(),
            };
            for (k, v) in patch_map {
                if v.is_null() {
                    target_map.remove(&k);
                } else {
                    let existing = target_map.remove(&k).unwrap_or(Value::Null);
                    let merged = rfc7396_merge_patch(existing, v);
                    target_map.insert(k, merged);
                }
            }
            Value::Object(target_map)
        }
        other => other,
    }
}

fn apply_meta_op(ir: &mut IslandIr, op_index: usize, op: &PatchOp) -> Result<(), PatchDiagnostic> {
    let PatchOp::MetaUpdate { patch } = op else {
        return Ok(());
    };

    if let Some(id_val) = patch.get("island_id") {
        if id_val != &Value::String(ir.meta.island_id.clone()) {
            return Err(PatchDiagnostic::new(
                Some(op_index),
                PatchErrorCode::ForbiddenPatchField,
                "meta.island_id",
                "meta.update cannot modify or remove island_id",
            ));
        }
    }

    let allowed = [
        "island_id",
        "name",
        "description",
        "icon",
        "accent",
        "capabilities",
        "cover_attachment_id",
    ];
    for key in patch.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(PatchDiagnostic::new(
                Some(op_index),
                PatchErrorCode::PatchDeserializationFailed,
                format!("meta.{key}"),
                format!("unknown IslandMeta field '{key}'"),
            ));
        }
    }

    let current = serde_json::to_value(&ir.meta).map_err(|e| {
        PatchDiagnostic::new(
            Some(op_index),
            PatchErrorCode::PatchDeserializationFailed,
            "meta",
            e.to_string(),
        )
    })?;
    let patched = rfc7396_merge_patch(current, Value::Object(patch.clone()));
    let next_meta: IslandMeta = serde_json::from_value(patched).map_err(|e| {
        PatchDiagnostic::new(
            Some(op_index),
            PatchErrorCode::PatchDeserializationFailed,
            "meta",
            format!("invalid meta patch: {e}"),
        )
    })?;
    ir.meta = next_meta;
    Ok(())
}

fn apply_theme_op(ir: &mut IslandIr, op_index: usize, op: &PatchOp) -> Result<(), PatchDiagnostic> {
    let PatchOp::ThemeUpdate { patch } = op else {
        return Ok(());
    };

    let allowed = [
        "style",
        "accent",
        "surface",
        "typography",
        "density",
        "banner",
        "pack_palette",
        "progress_style",
        "divider_style",
        "chart_geometry",
        "elevation_model",
        "custom_design",
        "custom",
    ];
    for key in patch.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(PatchDiagnostic::new(
                Some(op_index),
                PatchErrorCode::PatchDeserializationFailed,
                format!("theme.{key}"),
                format!("unknown ThemeSpec field '{key}'"),
            ));
        }
    }

    // Normalize `"custom"` alias to `"custom_design"` (and nested `"name"` to
    // `"custom_theme_name"`) before RFC 7396 merge patch so serde never drops or
    // duplicates keys against an existing `base_theme.custom_design`.
    let mut normalized_patch = patch.clone();
    if let Some(custom_val) = normalized_patch.remove("custom") {
        normalized_patch
            .entry("custom_design".to_string())
            .or_insert(custom_val);
    }
    if let Some(Value::Object(custom_obj)) = normalized_patch.get_mut("custom_design") {
        if let Some(name_val) = custom_obj.remove("name") {
            custom_obj
                .entry("custom_theme_name".to_string())
                .or_insert(name_val);
        }
    }

    let base_theme = ir.theme.clone().unwrap_or_default();
    let current = serde_json::to_value(&base_theme).map_err(|e| {
        PatchDiagnostic::new(
            Some(op_index),
            PatchErrorCode::PatchDeserializationFailed,
            "theme",
            e.to_string(),
        )
    })?;
    let patched = rfc7396_merge_patch(current, Value::Object(normalized_patch.clone()));
    let mut next_theme: ThemeSpec = serde_json::from_value(patched).map_err(|e| {
        PatchDiagnostic::new(
            Some(op_index),
            PatchErrorCode::PatchDeserializationFailed,
            "theme",
            format!("invalid theme patch: {e}"),
        )
    })?;

    // Clear stale pack_palette / custom_design when switching preset style without explicitly supplying replacements.
    if normalized_patch.contains_key("style") {
        if !normalized_patch.contains_key("pack_palette") {
            next_theme.pack_palette = None;
        }
        if !normalized_patch.contains_key("custom_design") {
            next_theme.custom_design = None;
        }
    }

    ir.theme = Some(next_theme);
    Ok(())
}

fn apply_schema_op(
    ir: &mut IslandIr,
    op_index: usize,
    op: &PatchOp,
) -> Result<(), PatchDiagnostic> {
    match op {
        PatchOp::SchemaAddEntity { entity, spec } => {
            if ir.schema.entities.contains_key(entity) {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::EntityAlreadyExists,
                    format!("schema.entities.{entity}"),
                    format!("entity '{entity}' already exists"),
                ));
            }
            ir.schema.entities.insert(entity.clone(), spec.clone());
            Ok(())
        }
        PatchOp::SchemaAddField {
            entity,
            field,
            spec,
        } => {
            let Some(ent) = ir.schema.entities.get_mut(entity) else {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::EntityNotFound,
                    format!("schema.entities.{entity}"),
                    format!("entity '{entity}' does not exist"),
                ));
            };
            if ent.fields.contains_key(field) {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::FieldAlreadyExists,
                    format!("schema.entities.{entity}.fields.{field}"),
                    format!("field '{field}' already exists on entity '{entity}'"),
                ));
            }
            ent.fields.insert(field.clone(), spec.clone());
            Ok(())
        }
        PatchOp::SchemaDeprecateField {
            entity,
            field,
            deprecated_at,
        } => {
            let Some(ent) = ir.schema.entities.get_mut(entity) else {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::EntityNotFound,
                    format!("schema.entities.{entity}"),
                    format!("entity '{entity}' does not exist"),
                ));
            };
            let Some(field_spec) = ent.fields.get_mut(field) else {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::FieldNotFound,
                    format!("schema.entities.{entity}.fields.{field}"),
                    format!("field '{field}' does not exist on entity '{entity}'"),
                ));
            };
            field_spec.deprecated_at = Some(*deprecated_at);
            Ok(())
        }
        _ => Ok(()),
    }
}

fn apply_state_op(ir: &mut IslandIr, op_index: usize, op: &PatchOp) -> Result<(), PatchDiagnostic> {
    match op {
        PatchOp::StateUpsert { key, spec } => {
            ir.state.insert(key.clone(), spec.clone());
            Ok(())
        }
        PatchOp::StateRemove { key } => {
            if ir.state.remove(key).is_none() {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::StateNotFound,
                    format!("state.{key}"),
                    format!("state key '{key}' does not exist"),
                ));
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn apply_query_op(ir: &mut IslandIr, op_index: usize, op: &PatchOp) -> Result<(), PatchDiagnostic> {
    match op {
        PatchOp::QueryUpsert { query_id, spec } => {
            ir.queries.insert(query_id.clone(), spec.clone());
            Ok(())
        }
        PatchOp::QueryRemove { query_id } => {
            if ir.queries.remove(query_id).is_none() {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::QueryNotFound,
                    format!("queries.{query_id}"),
                    format!("query '{query_id}' does not exist"),
                ));
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn apply_action_op(
    ir: &mut IslandIr,
    op_index: usize,
    op: &PatchOp,
) -> Result<(), PatchDiagnostic> {
    match op {
        PatchOp::ActionUpsert { action_id, def } => {
            ir.actions.insert(action_id.clone(), def.clone());
            Ok(())
        }
        PatchOp::ActionRemove { action_id } => {
            if ir.actions.remove(action_id).is_none() {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::ActionNotFound,
                    format!("actions.{action_id}"),
                    format!("action '{action_id}' does not exist"),
                ));
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

struct ViewOpMeta<'a> {
    view_id: &'a str,
    introduced: HashSet<String>,
    removed: HashSet<String>,
    required: HashSet<String>,
    is_remover: bool,
}

fn extract_view_op_meta<'a>(views: &BTreeMap<String, ViewNode>, op: &'a PatchOp) -> ViewOpMeta<'a> {
    match op {
        PatchOp::UiInsertNode {
            view_id,
            parent_id,
            anchor,
            node,
            ..
        } => {
            let mut required = HashSet::new();
            required.insert(parent_id.clone());
            if let PositionAnchor::Before { sibling_id } | PositionAnchor::After { sibling_id } =
                anchor
            {
                required.insert(sibling_id.clone());
            }
            ViewOpMeta {
                view_id,
                introduced: node.collect_subtree_ids().into_iter().collect(),
                removed: HashSet::new(),
                required,
                is_remover: false,
            }
        }
        PatchOp::UiUpdateNode {
            view_id, node_id, ..
        } => {
            let mut required = HashSet::new();
            required.insert(node_id.clone());
            ViewOpMeta {
                view_id,
                introduced: HashSet::new(),
                removed: HashSet::new(),
                required,
                is_remover: false,
            }
        }
        PatchOp::UiMoveNode {
            view_id,
            node_id,
            target_parent_id,
            anchor,
            ..
        } => {
            let mut required = HashSet::new();
            required.insert(node_id.clone());
            required.insert(target_parent_id.clone());
            if let PositionAnchor::Before { sibling_id } | PositionAnchor::After { sibling_id } =
                anchor
            {
                required.insert(sibling_id.clone());
            }
            ViewOpMeta {
                view_id,
                introduced: HashSet::new(),
                removed: HashSet::new(),
                required,
                is_remover: false,
            }
        }
        PatchOp::UiReplaceNode {
            view_id,
            node_id,
            new_node,
        } => {
            let mut required = HashSet::new();
            required.insert(node_id.clone());
            let mut removed = HashSet::new();
            if new_node.id != *node_id {
                removed.insert(node_id.clone());
            }
            ViewOpMeta {
                view_id,
                introduced: new_node.collect_subtree_ids().into_iter().collect(),
                removed,
                required,
                is_remover: false,
            }
        }
        PatchOp::UiRemoveNode { view_id, node_id } => {
            let mut required = HashSet::new();
            required.insert(node_id.clone());
            let mut removed = HashSet::new();
            removed.insert(node_id.clone());
            if let Some(target) = views.get(view_id).and_then(|root| root.find_node(node_id)) {
                removed.extend(target.collect_subtree_ids());
            }
            ViewOpMeta {
                view_id,
                introduced: HashSet::new(),
                removed,
                required,
                is_remover: true,
            }
        }
        _ => unreachable!("non-view op passed to extract_view_op_meta"),
    }
}

/// Topologically sorts view operations using Kahn's algorithm with original index tie-breaking.
fn sort_view_ops<'a>(
    views: &BTreeMap<String, ViewNode>,
    ops: &[(usize, &'a PatchOp)],
) -> Result<Vec<(usize, &'a PatchOp)>, PatchDiagnostic> {
    let n = ops.len();
    if n <= 1 {
        return Ok(ops.to_vec());
    }

    let metas: Vec<ViewOpMeta<'a>> = ops
        .iter()
        .map(|(_, op)| extract_view_op_meta(views, op))
        .collect();
    let mut adj: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
    let mut in_degree = vec![0usize; n];

    let mut add_edge = |u: usize, v: usize| {
        if u != v && adj[u].insert(v) {
            in_degree[v] += 1;
        }
    };

    for u in 0..n {
        for v in 0..n {
            if u == v || metas[u].view_id != metas[v].view_id {
                continue;
            }

            // 1. Producer -> Consumer: u introduces a node required by v.
            if metas[v]
                .required
                .iter()
                .any(|id| metas[u].introduced.contains(id))
            {
                add_edge(u, v);
            }

            // 2. Non-removing user -> Remover: u uses/anchors on a node removed by v.
            if !metas[u].is_remover
                && metas[u]
                    .required
                    .iter()
                    .any(|id| metas[v].removed.contains(id))
            {
                add_edge(u, v);
            }

            // 3. Remover -> Re-introducer: u removes an id that v re-introduces.
            if metas[u]
                .removed
                .iter()
                .any(|id| metas[v].introduced.contains(id))
            {
                add_edge(u, v);
            }
        }
    }

    let mut heap: BinaryHeap<Reverse<usize>> = BinaryHeap::new();
    for (i, &deg) in in_degree.iter().enumerate() {
        if deg == 0 {
            heap.push(Reverse(i));
        }
    }

    let mut sorted = Vec::with_capacity(n);
    while let Some(Reverse(u)) = heap.pop() {
        sorted.push(ops[u]);
        for &v in &adj[u] {
            in_degree[v] -= 1;
            if in_degree[v] == 0 {
                heap.push(Reverse(v));
            }
        }
    }

    if sorted.len() != n {
        let cycle_op_index = in_degree
            .iter()
            .enumerate()
            .find_map(|(i, &deg)| (deg > 0).then_some(ops[i].0));
        return Err(PatchDiagnostic::new(
            cycle_op_index,
            PatchErrorCode::CycleInViewOps,
            "views",
            "cyclic dependency detected among view patch operations",
        ));
    }

    Ok(sorted)
}

fn apply_view_op(ir: &mut IslandIr, op_index: usize, op: &PatchOp) -> Result<(), PatchDiagnostic> {
    match op {
        PatchOp::UiInsertNode {
            view_id,
            parent_id,
            slot,
            anchor,
            node,
        } => {
            let Some(root) = ir.views.get_mut(view_id) else {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::ViewNotFound,
                    format!("views.{view_id}"),
                    format!("view '{view_id}' not found"),
                ));
            };

            let existing_ids: HashSet<String> = root.collect_subtree_ids().into_iter().collect();
            let mut new_ids = HashSet::new();
            for id in node.collect_subtree_ids() {
                if !new_ids.insert(id.clone()) || existing_ids.contains(&id) {
                    return Err(PatchDiagnostic::new(
                        Some(op_index),
                        PatchErrorCode::DuplicateNodeId,
                        format!("views.{view_id}.{id}"),
                        format!("duplicate node id '{id}' in view '{view_id}'"),
                    ));
                }
            }

            let Some(parent) = root.find_node_mut(parent_id) else {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::ParentNotFound,
                    format!("views.{view_id}.{parent_id}"),
                    format!("parent node '{parent_id}' not found in view '{view_id}'"),
                ));
            };

            let target_slot = resolve_target_slot(parent, *slot, anchor, op_index, view_id)?;
            let Some(vec) = parent.slot_vec_mut(target_slot) else {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::InvalidSlot,
                    format!("views.{view_id}.{parent_id}"),
                    format!(
                        "node '{parent_id}' ({}) does not accept children in slot {:?}",
                        parent.kind.type_name(),
                        target_slot
                    ),
                ));
            };

            let insert_idx = resolve_anchor_index(vec, anchor, op_index, view_id, parent_id)?;
            vec.insert(insert_idx, node.clone());
            Ok(())
        }
        PatchOp::UiUpdateNode {
            view_id,
            node_id,
            props_patch,
        } => {
            for forbidden in FORBIDDEN_UI_PATCH_FIELDS {
                if props_patch.contains_key(*forbidden) {
                    return Err(PatchDiagnostic::new(
                        Some(op_index),
                        PatchErrorCode::ForbiddenPatchField,
                        format!("views.{view_id}.{node_id}.{forbidden}"),
                        format!(
                            "ui.update_node cannot modify structural/identity field '{forbidden}'; use ui.insert_node / ui.remove_node / ui.replace_node"
                        ),
                    ));
                }
            }

            let Some(root) = ir.views.get_mut(view_id) else {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::ViewNotFound,
                    format!("views.{view_id}"),
                    format!("view '{view_id}' not found"),
                ));
            };

            let Some(target) = root.find_node_mut(node_id) else {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::NodeNotFound,
                    format!("views.{view_id}.{node_id}"),
                    format!("node '{node_id}' not found in view '{view_id}'"),
                ));
            };

            let allowed = target.kind.allowed_patch_fields();
            for key in props_patch.keys() {
                if !matches!(
                    key.as_str(),
                    "column" | "node_style" | "tone_expr" | "cross_filter"
                ) && !allowed.contains(&key.as_str())
                {
                    return Err(PatchDiagnostic::new(
                        Some(op_index),
                        PatchErrorCode::PatchDeserializationFailed,
                        format!("views.{view_id}.{node_id}.{key}"),
                        format!(
                            "property '{key}' is not valid on primitive '{}'",
                            target.kind.type_name()
                        ),
                    ));
                }
            }

            let current_val = serde_json::to_value(&*target).map_err(|e| {
                PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::PatchDeserializationFailed,
                    format!("views.{view_id}.{node_id}"),
                    e.to_string(),
                )
            })?;
            let merged_val = rfc7396_merge_patch(current_val, Value::Object(props_patch.clone()));
            let updated: ViewNode = serde_json::from_value(merged_val).map_err(|e| {
                PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::PatchDeserializationFailed,
                    format!("views.{view_id}.{node_id}"),
                    format!("props_patch produced invalid node: {e}"),
                )
            })?;

            *target = updated;
            Ok(())
        }
        PatchOp::UiMoveNode {
            view_id,
            node_id,
            target_parent_id,
            slot,
            anchor,
        } => {
            let Some(root) = ir.views.get_mut(view_id) else {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::ViewNotFound,
                    format!("views.{view_id}"),
                    format!("view '{view_id}' not found"),
                ));
            };

            if root.id == *node_id {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::CannotRemoveRoot,
                    format!("views.{view_id}.{node_id}"),
                    "cannot move the root node of a view",
                ));
            }

            if let PositionAnchor::Before { sibling_id } | PositionAnchor::After { sibling_id } =
                anchor
            {
                if sibling_id == node_id {
                    return Err(PatchDiagnostic::new(
                        Some(op_index),
                        PatchErrorCode::InvalidAnchor,
                        format!("views.{view_id}.{node_id}"),
                        "ui.move_node anchor sibling_id cannot be the moved node itself",
                    ));
                }
            }

            let Some(moving_ref) = root.find_node(node_id) else {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::NodeNotFound,
                    format!("views.{view_id}.{node_id}"),
                    format!("node '{node_id}' not found in view '{view_id}'"),
                ));
            };

            if moving_ref.find_node(target_parent_id).is_some() {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::InvalidMoveTarget,
                    format!("views.{view_id}.{target_parent_id}"),
                    format!(
                        "cannot move node '{node_id}' into itself or descendant '{target_parent_id}'"
                    ),
                ));
            }

            let Some(target_parent_ref) = root.find_node(target_parent_id) else {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::ParentNotFound,
                    format!("views.{view_id}.{target_parent_id}"),
                    format!("target parent '{target_parent_id}' not found in view '{view_id}'"),
                ));
            };
            let target_slot =
                resolve_target_slot(target_parent_ref, *slot, anchor, op_index, view_id)?;
            if target_parent_ref.slot_vec(target_slot).is_none() {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::InvalidSlot,
                    format!("views.{view_id}.{target_parent_id}"),
                    format!(
                        "target parent '{target_parent_id}' ({}) does not accept children in slot {:?}",
                        target_parent_ref.kind.type_name(),
                        target_slot
                    ),
                ));
            }

            let removed_node = remove_child_from_tree(root, node_id, op_index, view_id)?;
            let target_parent = root.find_node_mut(target_parent_id).ok_or_else(|| {
                PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::ParentNotFound,
                    format!("views.{view_id}.{target_parent_id}"),
                    format!("target parent '{target_parent_id}' not found in view '{view_id}'"),
                )
            })?;
            let vec = target_parent.slot_vec_mut(target_slot).ok_or_else(|| {
                PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::InvalidSlot,
                    format!("views.{view_id}.{target_parent_id}"),
                    "target slot unavailable",
                )
            })?;
            let idx = resolve_anchor_index(vec, anchor, op_index, view_id, target_parent_id)?;
            vec.insert(idx, removed_node);
            Ok(())
        }
        PatchOp::UiReplaceNode {
            view_id,
            node_id,
            new_node,
        } => {
            let Some(root) = ir.views.get_mut(view_id) else {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::ViewNotFound,
                    format!("views.{view_id}"),
                    format!("view '{view_id}' not found"),
                ));
            };

            let Some(old_subtree_ids) = root
                .find_node(node_id)
                .map(|n| n.collect_subtree_ids().into_iter().collect::<HashSet<_>>())
            else {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::NodeNotFound,
                    format!("views.{view_id}.{node_id}"),
                    format!("node '{node_id}' not found in view '{view_id}'"),
                ));
            };

            let surviving_ids: HashSet<String> = root
                .collect_subtree_ids()
                .into_iter()
                .filter(|id| !old_subtree_ids.contains(id))
                .collect();

            let mut seen_new = HashSet::new();
            for id in new_node.collect_subtree_ids() {
                if !seen_new.insert(id.clone()) || surviving_ids.contains(&id) {
                    return Err(PatchDiagnostic::new(
                        Some(op_index),
                        PatchErrorCode::DuplicateNodeId,
                        format!("views.{view_id}.{id}"),
                        format!("replacement introduces duplicate node id '{id}'"),
                    ));
                }
            }

            let target = root.find_node_mut(node_id).ok_or_else(|| {
                PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::NodeNotFound,
                    format!("views.{view_id}.{node_id}"),
                    format!("node '{node_id}' not found in view '{view_id}'"),
                )
            })?;
            *target = new_node.clone();
            Ok(())
        }
        PatchOp::UiRemoveNode { view_id, node_id } => {
            let Some(root) = ir.views.get_mut(view_id) else {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::ViewNotFound,
                    format!("views.{view_id}"),
                    format!("view '{view_id}' not found"),
                ));
            };

            if root.id == *node_id {
                return Err(PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::CannotRemoveRoot,
                    format!("views.{view_id}.{node_id}"),
                    "cannot remove the root node of a view",
                ));
            }

            // Engine-level non-empty page guard: never allow removing the last visible block in Page.children.
            if let ViewNodeKind::Page { children, .. } = &root.kind {
                if children.len() == 1 && children[0].id == *node_id {
                    return Err(PatchDiagnostic::new(
                        Some(op_index),
                        PatchErrorCode::CannotRemoveLastPageChild,
                        format!("views.{view_id}.{node_id}"),
                        "页面至少需要保留一个内容区块，无法删除最后一个区块",
                    ));
                }
            }

            remove_child_from_tree(root, node_id, op_index, view_id)?;
            Ok(())
        }
        _ => Ok(()),
    }
}

fn resolve_target_slot(
    parent: &ViewNode,
    explicit_slot: Option<ContainerSlot>,
    anchor: &PositionAnchor,
    op_index: usize,
    view_id: &str,
) -> Result<ContainerSlot, PatchDiagnostic> {
    if let Some(slot) = explicit_slot {
        return Ok(slot);
    }

    if let PositionAnchor::Before { sibling_id } | PositionAnchor::After { sibling_id } = anchor {
        if let ViewNodeKind::Page { toolbar, .. } = &parent.kind {
            if toolbar.iter().any(|n| n.id == *sibling_id) {
                return Ok(ContainerSlot::Toolbar);
            }
        }
    }

    if parent.slot_vec(ContainerSlot::Children).is_some() {
        Ok(ContainerSlot::Children)
    } else {
        Err(PatchDiagnostic::new(
            Some(op_index),
            PatchErrorCode::InvalidSlot,
            format!("views.{view_id}.{}", parent.id),
            format!(
                "node '{}' ({}) has no child container",
                parent.id,
                parent.kind.type_name()
            ),
        ))
    }
}

fn resolve_anchor_index(
    children: &[ViewNode],
    anchor: &PositionAnchor,
    op_index: usize,
    view_id: &str,
    parent_id: &str,
) -> Result<usize, PatchDiagnostic> {
    match anchor {
        PositionAnchor::Prepend => Ok(0),
        PositionAnchor::Append => Ok(children.len()),
        PositionAnchor::Before { sibling_id } => children
            .iter()
            .position(|c| c.id == *sibling_id)
            .ok_or_else(|| {
                PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::SiblingNotFound,
                    format!("views.{view_id}.{parent_id}.{sibling_id}"),
                    format!("sibling '{sibling_id}' not found under '{parent_id}'"),
                )
            }),
        PositionAnchor::After { sibling_id } => children
            .iter()
            .position(|c| c.id == *sibling_id)
            .map(|i| i + 1)
            .ok_or_else(|| {
                PatchDiagnostic::new(
                    Some(op_index),
                    PatchErrorCode::SiblingNotFound,
                    format!("views.{view_id}.{parent_id}.{sibling_id}"),
                    format!("sibling '{sibling_id}' not found under '{parent_id}'"),
                )
            }),
    }
}

fn remove_child_from_tree(
    node: &mut ViewNode,
    target_id: &str,
    op_index: usize,
    view_id: &str,
) -> Result<ViewNode, PatchDiagnostic> {
    enum Outcome {
        Removed(Box<ViewNode>),
        ProtectedSlot,
        NotFound,
    }

    fn recurse(cur: &mut ViewNode, target_id: &str) -> Outcome {
        match &mut cur.kind {
            ViewNodeKind::Page {
                toolbar, children, ..
            } => {
                if let Some(pos) = toolbar.iter().position(|n| n.id == target_id) {
                    return Outcome::Removed(Box::new(toolbar.remove(pos)));
                }
                if let Some(pos) = children.iter().position(|n| n.id == target_id) {
                    return Outcome::Removed(Box::new(children.remove(pos)));
                }
                for child in toolbar.iter_mut().chain(children.iter_mut()) {
                    match recurse(child, target_id) {
                        Outcome::NotFound => {}
                        res => return res,
                    }
                }
                Outcome::NotFound
            }
            ViewNodeKind::Section { children, .. }
            | ViewNodeKind::VStack { children, .. }
            | ViewNodeKind::HStack { children, .. }
            | ViewNodeKind::MetricGrid { children, .. }
            | ViewNodeKind::Form { children, .. }
            | ViewNodeKind::LayoutFrame { children, .. } => {
                if let Some(pos) = children.iter().position(|n| n.id == target_id) {
                    return Outcome::Removed(Box::new(children.remove(pos)));
                }
                for child in children {
                    match recurse(child, target_id) {
                        Outcome::NotFound => {}
                        res => return res,
                    }
                }
                Outcome::NotFound
            }
            ViewNodeKind::ActionChips {
                children,
                custom_form,
                ..
            } => {
                if let Some(pos) = children.iter().position(|n| n.id == target_id) {
                    return Outcome::Removed(Box::new(children.remove(pos)));
                }
                for child in children {
                    match recurse(child, target_id) {
                        Outcome::NotFound => {}
                        res => return res,
                    }
                }
                if let Some(form) = custom_form.as_deref_mut() {
                    if form.id == target_id {
                        return Outcome::ProtectedSlot;
                    }
                    return recurse(form, target_id);
                }
                Outcome::NotFound
            }
            ViewNodeKind::List {
                item_template,
                empty_state,
                ..
            } => {
                if item_template.id == target_id || empty_state.id == target_id {
                    return Outcome::ProtectedSlot;
                }
                match recurse(item_template, target_id) {
                    Outcome::NotFound => recurse(empty_state, target_id),
                    res => res,
                }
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
                if empty.id == target_id {
                    return Outcome::ProtectedSlot;
                }
                recurse(empty, target_id)
            }
            _ => Outcome::NotFound,
        }
    }

    match recurse(node, target_id) {
        Outcome::Removed(removed) => Ok(*removed),
        Outcome::ProtectedSlot => Err(PatchDiagnostic::new(
            Some(op_index),
            PatchErrorCode::InvalidSlot,
            format!("views.{view_id}.{target_id}"),
            format!("cannot remove required List slot node '{target_id}'; use ui.replace_node"),
        )),
        Outcome::NotFound => Err(PatchDiagnostic::new(
            Some(op_index),
            PatchErrorCode::NodeNotFound,
            format!("views.{view_id}.{target_id}"),
            format!("node '{target_id}' not found in view '{view_id}'"),
        )),
    }
}

/// Helper used by tests or callers that want an index of all view node IDs in a view.
#[allow(dead_code)]
fn _collect_view_parents(root: &ViewNode) -> HashMap<String, String> {
    let mut map = HashMap::new();
    fn walk(node: &ViewNode, map: &mut HashMap<String, String>) {
        for (_, child) in node.all_child_nodes() {
            map.insert(child.id.clone(), node.id.clone());
            walk(child, map);
        }
    }
    walk(root, &mut map);
    map
}
