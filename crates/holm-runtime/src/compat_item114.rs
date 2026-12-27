//! Item114 / Item119 / Item129 compatibility projection for AI-generated "form + record list" IR.
//!
//! QA Item114 (B-FORM-01 / B-CARD-01), Item119 (B09), and Item129 (R4-F04) found that
//! AI-generated islands emit several pre-contract or partially wired dialects:
//!
//! * the schema carries proper Chinese field labels, or `field_input.label` repeats the
//!   raw key (`name`/`location`/`desire`) while placeholders are absent;
//! * a `record_row` interpolates bool, 1–5 scale, or English enum fields directly (either
//!   as `{{item.field}}` or bare `{{field}}`), leaking `true`/`false` or raw English tokens;
//! * row actions live under the non-contract list-level `item_actions` key with
//!   `args.id = "{{item.id}}"`, or a nested `page -> section -> list` emits a static
//!   `record_row` (no `on_tap`, no check-in/edit/delete buttons) alongside an incomplete
//!   `mode: "edit"` form missing `record_id`;
//! * the empty state points at `action_view` instead of a contract `action` binding.
//!
//! This module projects such JSON IR into the current contract dialect at the FFI
//! ingestion boundary. Built-in curated seeds and read-only cross-island / aggregated
//! lists are returned untouched; the projection is idempotent via `x_item114_compat`
//! (ignored by `IslandIr` serde) as well as structural guards.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value};

/// Marker inserted into projected JSON. Unknown to [`holm_ir::IslandIr`], so it is
/// dropped on parse; it guards re-projection within a process.
const MARKER: &str = "x_item114_compat";

/// All 13 built-in curated seed island IDs (`seeds/*.json`). Must remain strict byte-level no-ops.
const CURATED_SEED_ISLAND_IDS: &[&str] = &[
    "agent_approvals",
    "agent_task_inbox",
    "caffeine_tracker",
    "daily_ledger",
    "decision_journal",
    "eval_cockpit",
    "habit_pulse",
    "life_lab",
    "local_knowledge_cards",
    "object_afterlife",
    "temp_rule_lab",
    "user_manual",
    "weekend_handoff",
];

/// Maximum number of enum options rewritten into a nested `if(...)` display expression
/// (stays comfortably within `holm_expr::MAX_AST_DEPTH = 32` and `MAX_AST_NODES = 256`).
const MAX_REWRITTEN_ENUM_OPTIONS: usize = 16;

#[derive(Debug, thiserror::Error)]
pub enum CompatItem114Error {
    #[error("failed to parse IR JSON for item114 projection: {0}")]
    Json(#[from] serde_json::Error),
}

fn is_curated_seed_island(root: &Value) -> bool {
    root.pointer("/meta/island_id")
        .and_then(Value::as_str)
        .is_some_and(|id| CURATED_SEED_ISLAND_IDS.contains(&id))
}

/// Project legacy / static AI dialect JSON into contract IR JSON.
///
/// Returns the original string unchanged for all curated seeds and when no projection applies.
pub fn project_legacy_ir_json(raw: &str) -> Result<String, CompatItem114Error> {
    let mut root: Value = serde_json::from_str(raw)?;
    if root.get(MARKER).and_then(Value::as_bool) == Some(true) {
        return Ok(raw.to_string());
    }
    if is_curated_seed_island(&root) {
        return Ok(raw.to_string());
    }

    let index = build_index(&root);
    let mut proj = Proj {
        index,
        changed: false,
        bare_entities: BTreeSet::new(),
        synthesized_edit_views: BTreeMap::new(),
        entity_list_counts: BTreeMap::new(),
    };

    // 1. Align field_input labels/placeholders with schema labels.
    proj.relabel_deep(&mut root, None);

    // 2. Recursively discover `list` nodes anywhere inside `views.*` (including
    //    `page -> section -> list`, `v_stack -> list`, and top-level `views.<key>`),
    //    rewrite display templates, and project static local record rows into cards.
    let mut list_pointers = Vec::new();
    if let Some(views) = root.get("views") {
        collect_list_pointers(views, "/views", &mut list_pointers);
    }
    for ptr in list_pointers {
        proj.process_list(&ptr, &mut root);
    }

    // 3. Repair any pre-existing `mode: "edit"` forms missing `record_id` and close
    //    their `submit_action` / `navigate` parameter loop.
    proj.repair_broken_edit_forms(&mut root);

    // 4. Deterministic post-save feedback + dismiss for create forms that lack a toast/close.
    proj.augment_create_feedback(&mut root);

    if !proj.changed {
        return Ok(raw.to_string());
    }

    if let Some(obj) = root.as_object_mut() {
        obj.insert(MARKER.to_string(), Value::Bool(true));
    }
    Ok(serde_json::to_string(&root)?)
}

// ---------------------------------------------------------------------------
// Schema & query index
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct FieldInfo {
    label: Option<String>,
    ftype: String,
    min: Option<f64>,
    max: Option<f64>,
    enum_values: Vec<String>,
    enum_labels: BTreeMap<String, String>,
    system: bool,
}

#[derive(Debug, Default)]
struct EntityInfo {
    name: String,
    fields: BTreeMap<String, FieldInfo>,
}

#[derive(Debug, Clone, Default)]
struct QueryInfo {
    entity: Option<String>,
    is_cross_island: bool,
    is_aggregated: bool,
}

#[derive(Debug, Default)]
struct SchemaIndex {
    entities: BTreeMap<String, EntityInfo>,
    queries: BTreeMap<String, QueryInfo>,
    island_has_cjk: bool,
}

impl SchemaIndex {
    fn field(&self, entity: &str, field: &str) -> Option<&FieldInfo> {
        self.entities.get(entity).and_then(|e| e.fields.get(field))
    }

    /// Resolve a field name to its entity when exactly one entity declares it.
    fn find_field_entity(&self, field: &str) -> Option<String> {
        let mut hit: Option<String> = None;
        for (entity, info) in &self.entities {
            if info.fields.contains_key(field) {
                if hit.is_some() {
                    return None;
                }
                hit = Some(entity.clone());
            }
        }
        hit
    }
}

fn has_cjk(text: &str) -> bool {
    text.chars()
        .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c) || ('\u{3400}'..='\u{4dbf}').contains(&c))
}

fn views_contain_cjk(node: &Value) -> bool {
    match node {
        Value::Object(map) => {
            for (k, v) in map {
                if matches!(k.as_str(), "title" | "subtitle" | "label" | "placeholder") {
                    if v.as_str().is_some_and(has_cjk) {
                        return true;
                    }
                } else if views_contain_cjk(v) {
                    return true;
                }
            }
            false
        }
        Value::Array(items) => items.iter().any(views_contain_cjk),
        _ => false,
    }
}

fn build_index(root: &Value) -> SchemaIndex {
    let mut index = SchemaIndex::default();
    if root
        .pointer("/meta/name")
        .and_then(Value::as_str)
        .is_some_and(has_cjk)
        || root
            .pointer("/meta/description")
            .and_then(Value::as_str)
            .is_some_and(has_cjk)
    {
        index.island_has_cjk = true;
    }

    if let Some(entities) = root.pointer("/schema/entities").and_then(Value::as_object) {
        for (entity_name, entity_value) in entities {
            // Item119 B09: AI IR may name the entity with `label` ("旅行愿望")
            // and omit `name`. Falling back to the raw key leaked "wish" into
            // toasts/confirmations ("已添加wish").
            let name = entity_value
                .get("name")
                .and_then(Value::as_str)
                .or_else(|| entity_value.get("label").and_then(Value::as_str))
                .unwrap_or(entity_name)
                .to_string();
            if has_cjk(&name) {
                index.island_has_cjk = true;
            }
            let mut fields = BTreeMap::new();
            if let Some(field_map) = entity_value.get("fields").and_then(Value::as_object) {
                for (field_name, field_value) in field_map {
                    let label = field_value
                        .get("label")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    if label.as_deref().is_some_and(has_cjk) {
                        index.island_has_cjk = true;
                    }
                    let mut enum_values = Vec::new();
                    let mut enum_labels = BTreeMap::new();
                    if let Some(arr) = field_value.get("enum_values").and_then(Value::as_array) {
                        for item in arr {
                            if let Some(s) = item.as_str() {
                                enum_values.push(s.to_string());
                            } else if let Some(obj) = item.as_object() {
                                if let Some(val) = obj.get("value").and_then(Value::as_str) {
                                    enum_values.push(val.to_string());
                                    if let Some(lbl) = obj.get("label").and_then(Value::as_str) {
                                        if !lbl.trim().is_empty() {
                                            enum_labels
                                                .insert(val.to_string(), lbl.trim().to_string());
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if let Some(lbl_map) = field_value.get("enum_labels").and_then(Value::as_object)
                    {
                        for (k, v) in lbl_map {
                            if let Some(lbl) = v.as_str() {
                                if !lbl.trim().is_empty() {
                                    enum_labels.insert(k.clone(), lbl.trim().to_string());
                                }
                            }
                        }
                    }

                    fields.insert(
                        field_name.clone(),
                        FieldInfo {
                            label,
                            ftype: field_value
                                .get("field_type")
                                .and_then(Value::as_str)
                                .unwrap_or("text")
                                .to_string(),
                            min: field_value.get("min").and_then(Value::as_f64),
                            max: field_value.get("max").and_then(Value::as_f64),
                            enum_values,
                            enum_labels,
                            system: field_value
                                .get("system")
                                .and_then(Value::as_bool)
                                .unwrap_or(false),
                        },
                    );
                }
            }
            index
                .entities
                .insert(entity_name.clone(), EntityInfo { name, fields });
        }
    }

    if !index.island_has_cjk {
        if let Some(views) = root.get("views") {
            if views_contain_cjk(views) {
                index.island_has_cjk = true;
            }
        }
    }

    if let Some(queries) = root.get("queries").and_then(Value::as_object) {
        for (query_id, query_value) in queries {
            let entity = query_value
                .get("entity")
                .and_then(Value::as_str)
                .map(str::to_string);
            let is_cross_island = query_value
                .get("source_island_id")
                .is_some_and(|v| match v {
                    Value::Null => false,
                    Value::String(s) => !s.trim().is_empty(),
                    _ => true,
                });
            let has_group_by = query_value.get("group_by").is_some_and(|v| match v {
                Value::Null => false,
                Value::String(s) => !s.trim().is_empty(),
                _ => true,
            });
            let has_aggregate = query_value
                .get("aggregate")
                .and_then(Value::as_object)
                .is_some_and(|m| !m.is_empty());
            index.queries.insert(
                query_id.clone(),
                QueryInfo {
                    entity,
                    is_cross_island,
                    is_aggregated: has_group_by || has_aggregate,
                },
            );
        }
    }
    index
}

// ---------------------------------------------------------------------------
// Projection state
// ---------------------------------------------------------------------------

struct Proj {
    index: SchemaIndex,
    changed: bool,
    /// Entities whose `field_input.label` was a bare/empty raw key and got a
    /// Chinese projection label.
    bare_entities: BTreeSet<String>,
    /// Synthesized edit view keys per entity within this projection pass, so
    /// multiple lists targeting the same entity share one synthesized edit sheet.
    synthesized_edit_views: BTreeMap<String, String>,
    /// Per-entity projected list count for collision-free cluster/button node IDs.
    entity_list_counts: BTreeMap<String, usize>,
}

#[derive(Debug, Clone)]
struct LegacyAction {
    action: String,
    label: String,
    args: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ListTarget {
    LocalEntity(String),
    SkipReadOnly,
    Unresolved,
}

impl Proj {
    /// Recursively replace raw-key field labels with schema labels and add a
    /// localized placeholder only when the label was actually raw/empty.
    fn relabel_deep(&mut self, value: &mut Value, entity_hint: Option<&str>) {
        match value {
            Value::Object(map) => {
                let own_entity = map
                    .get("entity")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let hint = own_entity.as_deref().or(entity_hint).map(str::to_string);

                if map.get("type").and_then(Value::as_str) == Some("field_input") {
                    if let Some(field) = map.get("field").and_then(Value::as_str) {
                        let entity = hint.clone().or_else(|| self.index.find_field_entity(field));
                        if let Some(entity) = entity {
                            let info = self.index.field(&entity, field);
                            let raw_label = map.get("label").and_then(Value::as_str).unwrap_or("");
                            let needs_relabel = raw_label.trim().is_empty()
                                || raw_label.trim().eq_ignore_ascii_case(field);
                            if needs_relabel {
                                // Priority: curated schema label, then the common
                                // field dictionary, then a safe Chinese type
                                // fallback. A bare English key must never survive.
                                let resolved =
                                    resolve_field_label(&self.index, &entity, field, info);
                                if !resolved.trim().is_empty() {
                                    map.insert(
                                        "label".to_string(),
                                        Value::String(resolved.clone()),
                                    );
                                    let placeholder_missing = map
                                        .get("placeholder")
                                        .and_then(Value::as_str)
                                        .map(|p| p.trim().is_empty())
                                        .unwrap_or(true);
                                    if placeholder_missing {
                                        let fallback_info = info.cloned().unwrap_or_default();
                                        map.insert(
                                            "placeholder".to_string(),
                                            Value::String(placeholder_for(
                                                &fallback_info,
                                                &resolved,
                                            )),
                                        );
                                    }
                                    self.changed = true;
                                    self.index.island_has_cjk = true;
                                    self.bare_entities.insert(entity);
                                }
                            }
                        }
                    }
                }

                let next_hint = hint.as_deref().or(entity_hint);
                for child in map.values_mut() {
                    self.relabel_deep(child, next_hint);
                }
            }
            Value::Array(items) => {
                for item in items.iter_mut() {
                    self.relabel_deep(item, entity_hint);
                }
            }
            _ => {}
        }
    }

    fn process_list(&mut self, list_ptr: &str, root: &mut Value) {
        let target = {
            let Some(list) = root.pointer(list_ptr) else {
                return;
            };
            resolve_list_target(list, &self.index)
        };
        let ListTarget::LocalEntity(entity) = target else {
            // Read-only cross-island (`source_island_id`), grouped/aggregated summary
            // queries, and unresolvable lists must never get local CRUD card actions.
            return;
        };

        let (legacy, action_view, legacy_present, unwrapped_row, existing_on_tap) = {
            let Some(list) = root.pointer(list_ptr) else {
                return;
            };
            let legacy = collect_legacy_actions(list);
            let action_view = list
                .pointer("/empty_state/action_view")
                .and_then(Value::as_str)
                .map(str::to_string);
            let legacy_present = list.get("item_actions").is_some()
                || list.pointer("/item_template/item_actions").is_some();
            let unwrapped_row = is_unwrapped_record_row_list(list);
            let existing_on_tap = list
                .get("item_template")
                .and_then(Value::as_object)
                .filter(|obj| obj.get("type").and_then(Value::as_str) == Some("record_row"))
                .and_then(|obj| extract_valid_on_tap(obj, root));
            (
                legacy,
                action_view,
                legacy_present,
                unwrapped_row,
                existing_on_tap,
            )
        };
        let bare_labeled = self.bare_entities.contains(&entity);

        // Display-template fixes (bool -> localized status, bounded score -> scale,
        // English enum -> Chinese display label) apply when the row lacks an explicit
        // valid `on_tap`; rows with an authored valid `on_tap` keep their original
        // `on_tap` and display templates verbatim (R5-F01 F1).
        if existing_on_tap.is_none() {
            if let Some(list) = root.pointer_mut(list_ptr) {
                if rewrite_display_nodes(list, &self.index, &entity) {
                    self.changed = true;
                }
            }
        }

        if !legacy_present && action_view.is_none() && !bare_labeled && !unwrapped_row {
            return;
        }
        // Any non-seed local list without legacy `item_actions`/`action_view`
        // (whether bare-labeled, static `record_row`, or explicit `on_tap`
        // `record_row` without `list.on_delete` / inline buttons) receives the
        // full check-in/edit/delete B-CARD-01 card; the Item114 legacy-marker
        // path keeps its pinned button set.
        let full_card = !legacy_present && action_view.is_none();
        let reuse_existing_edit_tap = existing_on_tap
            .as_ref()
            .filter(|tap| on_tap_navigates(tap, root))
            .cloned();
        let needs_synth_edit = reuse_existing_edit_tap.is_none();

        let slug = sanitize(&entity);
        let list_occurrence = {
            let count = self.entity_list_counts.entry(entity.clone()).or_insert(0);
            *count += 1;
            *count
        };
        let node_suffix = if list_occurrence == 1 {
            slug.clone()
        } else {
            format!("{slug}_{list_occurrence}")
        };

        let entity_name = self
            .index
            .entities
            .get(&entity)
            .map(|e| e.name.clone())
            .unwrap_or_else(|| entity.clone());

        let open_edit_id = format!("it114_open_edit_{slug}");
        let save_edit_id = format!("it114_save_edit_{slug}");
        let delete_id = format!("it114_delete_{slug}");
        let open_create_id = format!("it114_open_create_{slug}");
        let checkin_btn_id = format!("it114_checkin_btn_{node_suffix}");
        let edit_btn_id = format!("it114_edit_btn_{node_suffix}");
        let delete_btn_id = format!("it114_delete_btn_{node_suffix}");
        let synth_checkin_id = format!("it114_checkin_{slug}");
        let edit_view_key = if needs_synth_edit {
            self.synthesized_edit_views
                .get(&entity)
                .cloned()
                .unwrap_or_else(|| {
                    let key = unique_view_key(root, &format!("it114_edit_{slug}"));
                    self.synthesized_edit_views
                        .insert(entity.clone(), key.clone());
                    key
                })
        } else {
            String::new()
        };

        // B-CARD-01: locate (or synthesize) the check-in toggle so the card can
        // expose it even when the AI IR never wired it to a row action.
        let checkin_binding = find_checkin_binding(root, &self.index, &entity);
        let scale_field = find_scale_field(&self.index, &entity);

        let create_form = find_entity_form(root, &entity, "create");
        let existing_edit_form = find_entity_form(root, &entity, "edit");
        let create_view_key = create_form
            .as_ref()
            .map(|(key, _)| key.clone())
            .or(action_view.clone());

        // Edit form fields: reuse the (relabeled or Chinese) create form fields,
        // falling back to an existing edit form, then to the schema.
        let edit_children: Vec<Value> = create_form
            .as_ref()
            .or(existing_edit_form.as_ref())
            .and_then(|(_, form)| {
                form.get("children")
                    .and_then(Value::as_array)
                    .cloned()
                    .filter(|children| !children.is_empty())
            })
            .unwrap_or_else(|| self.schema_field_inputs(&entity))
            .into_iter()
            .filter(|child| {
                if child.get("type").and_then(Value::as_str) != Some("field_input") {
                    return true;
                }
                let Some(field) = child.get("field").and_then(Value::as_str) else {
                    return true;
                };
                !self.index.field(&entity, field).is_some_and(|fi| fi.system)
            })
            .collect();

        let edit_form = json!({
            "id": format!("it114_edit_form_{slug}"),
            "type": "form",
            "entity": entity,
            "mode": "edit",
            "record_id": "{{params.record_id}}",
            "submit_action": save_edit_id,
            "submit_label": "保存修改",
            "children": edit_children,
        });
        let edit_page = json!({
            "id": format!("it114_edit_page_{slug}"),
            "type": "page",
            "title": format!("编辑{entity_name}"),
            "children": [
                edit_form,
                json!({
                    "id": format!("it114_edit_delete_btn_{slug}"),
                    "type": "button",
                    "label": format!("删除{entity_name}"),
                    "icon": "trash",
                    "style": "destructive",
                    "action": {
                        "action": delete_id,
                        "params": { "record_id": "{{params.record_id}}" }
                    }
                })
            ]
        });

        let mut update_data = Map::new();
        if let Some(children) = edit_form.get("children").and_then(Value::as_array) {
            for child in children {
                if child.get("type").and_then(Value::as_str) == Some("field_input") {
                    if let Some(field) = child.get("field").and_then(Value::as_str) {
                        update_data
                            .insert(field.to_string(), Value::String(format!("form.{field}")));
                    }
                }
            }
        }
        let save_action = json!({
            "label": "保存修改",
            "steps": [
                { "op": "update_record", "entity": entity, "record_id": "params.record_id", "data": update_data },
                { "op": "haptic", "style": "success" },
                { "op": "toast", "message": "已保存修改", "tone": "positive" },
                { "op": "dismiss" }
            ]
        });
        let delete_action = json!({
            "label": "删除",
            "confirm": {
                "title": format!("确认删除{entity_name}？"),
                "message": "删除后该记录将无法恢复。",
                "confirm_label": "删除",
                "cancel_label": "取消",
                "destructive": true
            },
            "steps": [
                { "op": "delete_record", "entity": entity, "record_id": "args.record_id" },
                { "op": "haptic", "style": "warning" },
                { "op": "toast", "message": format!("已删除{entity_name}"), "tone": "neutral" },
                { "op": "dismiss" }
            ]
        });
        let open_edit_action = json!({
            "label": "编辑",
            "steps": [
                {
                    "op": "navigate",
                    "view_id": edit_view_key,
                    "presentation": "sheet",
                    "params": { "record_id": "args.record_id" }
                }
            ]
        });

        // Build the row cluster: original record row (tap to edit) + actions row.
        let mut row = root
            .pointer(&format!("{list_ptr}/item_template"))
            .cloned()
            .unwrap_or_else(|| {
                json!({
                    "id": format!("it114_row_{node_suffix}"),
                    "type": "record_row"
                })
            });
        if let Some(row_obj) = row.as_object_mut() {
            if let Some(tap) = &existing_on_tap {
                // R5-F01 F1: preserve the authored valid `on_tap` and display templates.
                row_obj.insert("on_tap".to_string(), tap.clone());
            } else {
                row_obj.insert(
                    "on_tap".to_string(),
                    json!({
                        "action": open_edit_id,
                        "params": { "record_id": "{{item._id}}" }
                    }),
                );
                // B-CARD-01: supplement degree / check-in tokens when not already
                // referenced anywhere on the record_row (either via `item.<field>` or
                // bare `<field>` in title/subtitle/trailing/badge/progress).
                let mut fragments: Vec<String> = Vec::new();
                if let Some(scale) = &scale_field {
                    if !row_references_field(row_obj, scale) {
                        let expr = rewrite_inner(&format!("item.{scale}"), &self.index, &entity);
                        fragments.push(format!("{{{{{expr}}}}}"));
                    }
                }
                if let Some(checkin) = &checkin_binding {
                    if !row_references_field(row_obj, &checkin.field) {
                        let expr =
                            rewrite_inner(&format!("item.{}", checkin.field), &self.index, &entity);
                        fragments.push(format!("{{{{{expr}}}}}"));
                    }
                }
                if !fragments.is_empty() {
                    let mut subtitle = row_obj
                        .get("subtitle")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .unwrap_or_default();
                    for fragment in fragments {
                        if subtitle.is_empty() {
                            subtitle = fragment;
                        } else {
                            subtitle.push_str(" · ");
                            subtitle.push_str(&fragment);
                        }
                    }
                    row_obj.insert("subtitle".to_string(), Value::String(subtitle));
                }
            }
        }

        let mut buttons = Vec::new();
        if full_card {
            // B-CARD-01 full card: check-in / edit / delete.
            if let Some(binding) = &checkin_binding {
                let (action_id, param_key) = if binding.action_id.is_empty() {
                    let checkin_action = json!({
                        "label": "打卡",
                        "steps": [
                            { "op": "update_record", "entity": entity,
                              "record_id": "args.record_id",
                              "data": { binding.field.clone(): "true" } },
                            { "op": "haptic", "style": "success" },
                            { "op": "toast", "message": "已打卡", "tone": "positive" }
                        ]
                    });
                    if let Some(actions) = ensure_object_field(root, "actions") {
                        actions
                            .entry(synth_checkin_id.clone())
                            .or_insert(checkin_action);
                    }
                    (synth_checkin_id.clone(), "record_id".to_string())
                } else {
                    self.append_success_feedback(root, &binding.action_id, "已打卡");
                    (binding.action_id.clone(), binding.arg_key.clone())
                };
                buttons.push(json!({
                    "id": checkin_btn_id,
                    "type": "icon_button",
                    "icon": "checkmark.circle",
                    "label": "打卡",
                    "action": {
                        "action": action_id,
                        "params": { param_key: "{{item._id}}" }
                    }
                }));
            }
            let edit_action_binding = reuse_existing_edit_tap.clone().unwrap_or_else(|| {
                json!({
                    "action": open_edit_id,
                    "params": { "record_id": "{{item._id}}" }
                })
            });
            buttons.push(json!({
                "id": edit_btn_id,
                "type": "icon_button",
                "icon": "pencil",
                "label": "编辑",
                "action": edit_action_binding
            }));
            buttons.push(json!({
                "id": delete_btn_id,
                "type": "icon_button",
                "icon": "trash",
                "label": "删除",
                "action": {
                    "action": delete_id,
                    "params": { "record_id": "{{item._id}}" }
                }
            }));
        } else {
            for (index, legacy_action) in legacy.iter().enumerate() {
                let mut params = Map::new();
                for (key, raw) in &legacy_action.args {
                    params.insert(key.clone(), Value::String(rewrite_item_id(raw)));
                }
                let button_id = format!(
                    "it114_btn_{}_{}_{}",
                    node_suffix,
                    sanitize(&legacy_action.action),
                    index
                );
                buttons.push(json!({
                    "id": button_id,
                    "type": "icon_button",
                    "icon": icon_for(&legacy_action.action, &legacy_action.label),
                    "label": legacy_action.label,
                    "action": {
                        "action": legacy_action.action,
                        "params": params
                    }
                }));
                let feedback_message = if legacy_action.label.starts_with("已") {
                    legacy_action.label.clone()
                } else {
                    format!("已{}", legacy_action.label)
                };
                self.append_success_feedback(root, &legacy_action.action, &feedback_message);
            }
            buttons.push(json!({
                "id": delete_btn_id,
                "type": "icon_button",
                "icon": "trash",
                "label": "删除",
                "action": {
                    "action": delete_id,
                    "params": { "record_id": "{{item._id}}" }
                }
            }));
        }

        // Layout (Item114 P1 rework, B-CARD-01): stack the record_row on top so it
        // owns the full 360dp card width, and place action buttons in their own HStack below.
        let actions_row = json!({
            "id": format!("it114_actions_{node_suffix}"),
            "type": "h_stack",
            "spacing": 8,
            "children": buttons
        });
        let cluster_obj = json!({
            "id": format!("it114_cluster_{node_suffix}"),
            "type": "v_stack",
            "spacing": 8,
            "children": [row, actions_row]
        });

        let mut bound_open_create = false;
        if let Some(list_obj) = root.pointer_mut(list_ptr).and_then(Value::as_object_mut) {
            list_obj.insert("item_template".to_string(), cluster_obj);
            list_obj.remove("item_actions");
            list_obj.remove("row_actions");
            if let Some(empty) = list_obj
                .get_mut("empty_state")
                .and_then(Value::as_object_mut)
            {
                if create_view_key.is_some() {
                    let had_action_view = empty.remove("action_view").is_some();
                    // Item119: bind the create CTA only when the empty state
                    // has no action at all. An existing binding is left untouched.
                    if empty.get("action").is_none() {
                        empty.insert(
                            "action".to_string(),
                            json!({ "action": open_create_id, "params": {} }),
                        );
                        empty.insert(
                            "action_label".to_string(),
                            Value::String(format!("添加{entity_name}")),
                        );
                        bound_open_create = true;
                    } else if had_action_view {
                        bound_open_create = true;
                    }
                }
            }
        }

        if let Some(actions) = ensure_object_field(root, "actions") {
            actions.entry(delete_id).or_insert(delete_action);
            if needs_synth_edit {
                actions.entry(save_edit_id).or_insert(save_action);
                actions.entry(open_edit_id).or_insert(open_edit_action);
            }
            if bound_open_create || (needs_synth_edit && create_view_key.is_some()) {
                if let Some(create_key) = &create_view_key {
                    actions.entry(open_create_id).or_insert(json!({
                        "label": "添加",
                        "steps": [
                            { "op": "navigate", "view_id": create_key, "presentation": "sheet" }
                        ]
                    }));
                }
            }
        }
        if needs_synth_edit {
            if let Some(views) = ensure_object_field(root, "views") {
                views.entry(edit_view_key).or_insert(edit_page);
            }
        }

        self.changed = true;
    }

    /// Repair pre-existing `mode: "edit"` forms and close their `submit_action` /
    /// `navigate` parameter loop (even when `form.record_id` was already filled by
    /// bridge normalization, e.g. R5 E3 `edit_wish` with `record_id: "form._id"` and
    /// no toast/dismiss).
    fn repair_broken_edit_forms(&mut self, root: &mut Value) {
        let mut edit_forms = Vec::new();
        if let Some(views) = root.get("views").and_then(Value::as_object) {
            for (view_key, node) in views {
                let ptr = format!("/views/{}", escape_json_pointer(view_key));
                collect_forms_in_view(view_key, node, &ptr, "edit", &mut edit_forms);
            }
        }

        for (view_key, form_ptr, entity, submit_action) in edit_forms {
            let missing_record_id = root
                .pointer(&form_ptr)
                .and_then(|f| f.get("record_id"))
                .and_then(Value::as_str)
                .map(|s| s.trim().is_empty())
                .unwrap_or(true);

            if missing_record_id {
                if let Some(form_obj) = root.pointer_mut(&form_ptr).and_then(Value::as_object_mut) {
                    form_obj.insert(
                        "record_id".to_string(),
                        Value::String("{{params.record_id}}".to_string()),
                    );
                    self.changed = true;
                }
            }

            if !submit_action.is_empty() {
                if let Some(steps) = root
                    .get_mut("actions")
                    .and_then(Value::as_object_mut)
                    .and_then(|a| a.get_mut(&submit_action))
                    .and_then(|act| act.get_mut("steps"))
                    .and_then(Value::as_array_mut)
                {
                    for step in steps.iter_mut() {
                        if step.get("op").and_then(Value::as_str) != Some("update_record") {
                            continue;
                        }
                        if !entity.is_empty()
                            && step.get("entity").and_then(Value::as_str) != Some(entity.as_str())
                        {
                            continue;
                        }
                        let raw_rid = step
                            .get("record_id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim();
                        if matches!(raw_rid, "" | "form._id" | "_id" | "id" | "form.id") {
                            if let Some(step_obj) = step.as_object_mut() {
                                step_obj.insert(
                                    "record_id".to_string(),
                                    Value::String(
                                        "coalesce(form._id, params.record_id, args.record_id)"
                                            .to_string(),
                                    ),
                                );
                                self.changed = true;
                            }
                        }
                    }
                }
                self.append_success_feedback(root, &submit_action, "已保存修改");
                self.ensure_dismiss_after_create(root, &submit_action);
            }

            // Ensure any `navigate` targeting `view_key` supplies a resilient `params.record_id`.
            let mut has_nav_provider = false;
            if let Some(actions) = root.get_mut("actions").and_then(Value::as_object_mut) {
                for action in actions.values_mut() {
                    let Some(steps) = action.get_mut("steps").and_then(Value::as_array_mut) else {
                        continue;
                    };
                    for step in steps.iter_mut() {
                        if step.get("op").and_then(Value::as_str) != Some("navigate") {
                            continue;
                        }
                        if step.get("view_id").and_then(Value::as_str) != Some(view_key.as_str()) {
                            continue;
                        }
                        has_nav_provider = true;
                        if let Some(step_obj) = step.as_object_mut() {
                            let params = step_obj
                                .entry("params")
                                .or_insert_with(|| json!({}))
                                .as_object_mut();
                            if let Some(params) = params {
                                let existing_rid = params
                                    .get("record_id")
                                    .and_then(Value::as_str)
                                    .map(str::trim)
                                    .unwrap_or("");
                                if existing_rid.is_empty() {
                                    let expr = if params.contains_key("id") {
                                        "coalesce(args.record_id, args.id)"
                                    } else {
                                        "args.record_id"
                                    };
                                    params.insert(
                                        "record_id".to_string(),
                                        Value::String(expr.to_string()),
                                    );
                                    self.changed = true;
                                } else if existing_rid == "args._id" {
                                    params.insert(
                                        "record_id".to_string(),
                                        Value::String(
                                            "coalesce(args.record_id, args._id)".to_string(),
                                        ),
                                    );
                                    self.changed = true;
                                } else if existing_rid == "args.id" {
                                    params.insert(
                                        "record_id".to_string(),
                                        Value::String(
                                            "coalesce(args.record_id, args.id)".to_string(),
                                        ),
                                    );
                                    self.changed = true;
                                }
                            }
                        }
                    }
                }
                if missing_record_id && !has_nav_provider && view_key != "home" {
                    let nav_action_id = format!("it114_nav_{}", sanitize(&view_key));
                    actions.entry(nav_action_id).or_insert_with(|| {
                        json!({
                            "label": "编辑",
                            "steps": [
                                {
                                    "op": "navigate",
                                    "view_id": view_key,
                                    "presentation": "sheet",
                                    "params": { "record_id": "args.record_id" }
                                }
                            ]
                        })
                    });
                    self.changed = true;
                }
            }
        }
    }

    /// Add haptic + success toast to a write action that lacks feedback.
    fn append_success_feedback(&mut self, root: &mut Value, action_id: &str, message: &str) {
        let Some(action) = root
            .get_mut("actions")
            .and_then(Value::as_object_mut)
            .and_then(|actions| actions.get_mut(action_id))
        else {
            return;
        };
        let has_toast = action
            .get("steps")
            .and_then(Value::as_array)
            .map(|steps| {
                steps
                    .iter()
                    .any(|step| step.get("op").and_then(Value::as_str) == Some("toast"))
            })
            .unwrap_or(false);
        if has_toast {
            return;
        }
        if let Some(steps) = action
            .as_object_mut()
            .and_then(|obj| obj.entry("steps").or_insert(json!([])).as_array_mut())
        {
            steps.push(json!({ "op": "haptic", "style": "success" }));
            steps.push(json!({ "op": "toast", "message": message, "tone": "positive" }));
            self.changed = true;
        }
    }

    fn augment_create_feedback(&mut self, root: &mut Value) {
        let mut raw_forms = Vec::new();
        if let Some(views) = root.get("views").and_then(Value::as_object) {
            for (view_key, node) in views {
                let ptr = format!("/views/{}", escape_json_pointer(view_key));
                collect_forms_in_view(view_key, node, &ptr, "create", &mut raw_forms);
            }
        }

        let forms: Vec<(String, String)> = raw_forms
            .into_iter()
            .filter_map(|(_view_key, _ptr, entity, action)| {
                if action.is_empty() {
                    return None;
                }
                let entity_name = self
                    .index
                    .entities
                    .get(&entity)
                    .map(|e| e.name.clone())
                    .unwrap_or(entity);
                Some((action, entity_name))
            })
            .collect();

        for (action_id, entity_name) in forms {
            self.append_success_feedback(root, &action_id, &format!("已添加{entity_name}"));
            self.ensure_dismiss_after_create(root, &action_id);
        }
    }

    /// Close a form after a successful write so the draft cannot linger.
    ///
    /// Only appends `dismiss` when the action has no close/navigation step anywhere
    /// (including nested `branch` steps), so explicit flows are never double-dismissed.
    fn ensure_dismiss_after_create(&mut self, root: &mut Value, action_id: &str) {
        let Some(action) = root
            .get_mut("actions")
            .and_then(Value::as_object_mut)
            .and_then(|actions| actions.get_mut(action_id))
        else {
            return;
        };
        let Some(steps) = action
            .as_object_mut()
            .and_then(|obj| obj.get_mut("steps"))
            .and_then(Value::as_array_mut)
        else {
            return;
        };
        if Self::steps_have_close(steps) {
            return;
        }
        steps.push(json!({ "op": "dismiss" }));
        self.changed = true;
    }

    /// Whether any step (recursing into `branch` children) navigates or dismisses.
    fn steps_have_close(steps: &[Value]) -> bool {
        steps
            .iter()
            .any(|step| match step.get("op").and_then(Value::as_str) {
                Some("dismiss") | Some("navigate") | Some("navigate_island") => true,
                Some("branch") => {
                    let nested = step
                        .get("then")
                        .and_then(Value::as_array)
                        .into_iter()
                        .chain(step.get("else_steps").and_then(Value::as_array))
                        .flatten()
                        .cloned()
                        .collect::<Vec<_>>();
                    Self::steps_have_close(&nested)
                }
                _ => false,
            })
    }

    fn schema_field_inputs(&self, entity: &str) -> Vec<Value> {
        let Some(info) = self.index.entities.get(entity) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (field, field_info) in &info.fields {
            if field_info.system {
                continue;
            }
            let label = resolve_field_label(&self.index, entity, field, Some(field_info));
            out.push(json!({
                "id": format!("it114_input_{}", sanitize(field)),
                "type": "field_input",
                "field": field,
                "label": label,
                "placeholder": placeholder_for(field_info, &label),
            }));
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Pure helpers
// ---------------------------------------------------------------------------

fn escape_json_pointer(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

fn ensure_object_field<'a>(root: &'a mut Value, key: &str) -> Option<&'a mut Map<String, Value>> {
    root.as_object_mut()?
        .entry(key.to_string())
        .or_insert_with(|| json!({}))
        .as_object_mut()
}

/// Recursively collect RFC 6901 JSON Pointers for every `"type": "list"` node
/// under `views.*`, stopping at the `list` boundary so `item_template` /
/// `empty_state` children are not rescanned as separate top-level lists.
fn collect_list_pointers(value: &Value, current_ptr: &str, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if map.get("type").and_then(Value::as_str) == Some("list") {
                out.push(current_ptr.to_string());
                return;
            }
            for (k, v) in map {
                let next_ptr = format!("{current_ptr}/{}", escape_json_pointer(k));
                collect_list_pointers(v, &next_ptr, out);
            }
        }
        Value::Array(items) => {
            for (idx, v) in items.iter().enumerate() {
                let next_ptr = format!("{current_ptr}/{idx}");
                collect_list_pointers(v, &next_ptr, out);
            }
        }
        _ => {}
    }
}

/// Recursively collect `(top_level_view_key, form_pointer, entity, submit_action)`
/// for all `"type": "form"` nodes matching `target_mode` under a top-level view.
fn collect_forms_in_view(
    view_key: &str,
    node: &Value,
    current_ptr: &str,
    target_mode: &str,
    out: &mut Vec<(String, String, String, String)>,
) {
    match node {
        Value::Object(map) => {
            if map.get("type").and_then(Value::as_str) == Some("form")
                && map.get("mode").and_then(Value::as_str) == Some(target_mode)
            {
                let entity = map
                    .get("entity")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let submit_action = map
                    .get("submit_action")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                out.push((
                    view_key.to_string(),
                    current_ptr.to_string(),
                    entity,
                    submit_action,
                ));
            }
            for (k, v) in map {
                let next_ptr = format!("{current_ptr}/{}", escape_json_pointer(k));
                collect_forms_in_view(view_key, v, &next_ptr, target_mode, out);
            }
        }
        Value::Array(items) => {
            for (idx, v) in items.iter().enumerate() {
                let next_ptr = format!("{current_ptr}/{idx}");
                collect_forms_in_view(view_key, v, &next_ptr, target_mode, out);
            }
        }
        _ => {}
    }
}

fn find_entity_form(root: &Value, entity: &str, target_mode: &str) -> Option<(String, Value)> {
    let views = root.get("views").and_then(Value::as_object)?;
    let mut hits = Vec::new();
    for (view_key, node) in views {
        let ptr = format!("/views/{}", escape_json_pointer(view_key));
        collect_forms_in_view(view_key, node, &ptr, target_mode, &mut hits);
    }
    for (view_key, form_ptr, form_entity, _) in hits {
        if form_entity == entity {
            if let Some(form_val) = root.pointer(&form_ptr) {
                return Some((view_key, form_val.clone()));
            }
        }
    }
    None
}

fn resolve_list_target(list: &Value, index: &SchemaIndex) -> ListTarget {
    if list.get("source_island_id").is_some_and(|v| match v {
        Value::Null => false,
        Value::String(s) => !s.trim().is_empty(),
        _ => true,
    }) {
        return ListTarget::SkipReadOnly;
    }

    if let Some(data) = list.get("data").and_then(Value::as_str) {
        let query_id = data.strip_prefix("queries.").unwrap_or(data).trim();
        if let Some(qinfo) = index.queries.get(query_id) {
            if qinfo.is_cross_island || qinfo.is_aggregated {
                return ListTarget::SkipReadOnly;
            }
            if let Some(entity) = &qinfo.entity {
                if index.entities.contains_key(entity) {
                    return ListTarget::LocalEntity(entity.clone());
                }
                return ListTarget::Unresolved;
            }
        }
        if index.entities.contains_key(query_id) {
            return ListTarget::LocalEntity(query_id.to_string());
        }
    }

    if let Some(entity) = list.get("entity").and_then(Value::as_str) {
        if index.entities.contains_key(entity) {
            return ListTarget::LocalEntity(entity.to_string());
        }
    }

    if index.entities.len() == 1 {
        if let Some(only_entity) = index.entities.keys().next() {
            return ListTarget::LocalEntity(only_entity.clone());
        }
    }
    ListTarget::Unresolved
}

fn node_has_interactive_controls(node: &Value) -> bool {
    match node {
        Value::Object(map) => {
            if matches!(
                map.get("type").and_then(Value::as_str),
                Some("button" | "icon_button" | "action_chips" | "chip_item")
            ) {
                return true;
            }
            map.values().any(node_has_interactive_controls)
        }
        Value::Array(items) => items.iter().any(node_has_interactive_controls),
        _ => false,
    }
}

/// Whether a `list` node's `item_template` is an unwrapped single `record_row`
/// (with or without `on_tap`) lacking `list.on_delete` and inline button controls.
fn is_unwrapped_record_row_list(list: &Value) -> bool {
    if list.get("on_delete").is_some_and(|v| !v.is_null()) {
        return false;
    }
    let Some(tpl) = list.get("item_template") else {
        return false;
    };
    let Some(tpl_obj) = tpl.as_object() else {
        return false;
    };
    if tpl_obj.get("type").and_then(Value::as_str) != Some("record_row") {
        return false;
    }
    !node_has_interactive_controls(tpl)
}

/// Extract an existing `on_tap` binding when it references a valid action in `actions`,
/// migrating any legacy `item.id` parameter references to `item._id`.
fn extract_valid_on_tap(row_obj: &Map<String, Value>, root: &Value) -> Option<Value> {
    let tap = row_obj.get("on_tap")?;
    let tap_obj = tap.as_object()?;
    let action_id = tap_obj.get("action").and_then(Value::as_str)?.trim();
    if action_id.is_empty() {
        return None;
    }
    let action_exists = root
        .get("actions")
        .and_then(Value::as_object)
        .is_some_and(|actions| actions.contains_key(action_id));
    if !action_exists {
        return None;
    }
    let mut cloned = tap_obj.clone();
    if let Some(params) = cloned.get_mut("params").and_then(Value::as_object_mut) {
        for val in params.values_mut() {
            if let Some(raw) = val.as_str() {
                let migrated = rewrite_item_id(raw);
                if migrated != raw {
                    *val = Value::String(migrated);
                }
            }
        }
    }
    Some(Value::Object(cloned))
}

fn steps_contain_navigate(steps: &[Value]) -> bool {
    steps
        .iter()
        .any(|step| match step.get("op").and_then(Value::as_str) {
            Some("navigate") => true,
            Some("branch") => {
                let nested = step
                    .get("then")
                    .and_then(Value::as_array)
                    .into_iter()
                    .chain(step.get("else_steps").and_then(Value::as_array))
                    .flatten()
                    .cloned()
                    .collect::<Vec<_>>();
                steps_contain_navigate(&nested)
            }
            _ => false,
        })
}

fn on_tap_navigates(tap: &Value, root: &Value) -> bool {
    let Some(action_id) = tap.get("action").and_then(Value::as_str) else {
        return false;
    };
    root.get("actions")
        .and_then(Value::as_object)
        .and_then(|actions| actions.get(action_id.trim()))
        .and_then(|action| action.get("steps"))
        .and_then(Value::as_array)
        .is_some_and(|steps| steps_contain_navigate(steps))
}

fn unique_view_key(root: &Value, base: &str) -> String {
    let exists = |candidate: &str| {
        root.get("views")
            .and_then(Value::as_object)
            .is_some_and(|views| views.contains_key(candidate))
    };
    if !exists(base) {
        return base.to_string();
    }
    let mut i = 1;
    loop {
        let candidate = format!("{base}_{i}");
        if !exists(&candidate) {
            return candidate;
        }
        i += 1;
    }
}

fn collect_legacy_actions(list: &Value) -> Vec<LegacyAction> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let sources = [
        list.clone(),
        list.get("item_template").cloned().unwrap_or(Value::Null),
    ];
    for source in &sources {
        let Some(items) = source.get("item_actions").and_then(Value::as_array) else {
            continue;
        };
        for item in items {
            let Some(action) = item.get("action").and_then(Value::as_str) else {
                continue;
            };
            let label = item
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or(action)
                .to_string();
            let mut args = BTreeMap::new();
            if let Some(arg_map) = item.get("args").and_then(Value::as_object) {
                for (key, value) in arg_map {
                    if let Some(raw) = value.as_str() {
                        args.insert(key.clone(), raw.to_string());
                    }
                }
            }
            let dedup = format!("{action}|{label}");
            if seen.insert(dedup) {
                out.push(LegacyAction {
                    action: action.to_string(),
                    label,
                    args,
                });
            }
        }
    }
    out
}

/// Whether any display slot on a `record_row` already references `field` (either
/// as `item.<field>` or bare `<field>` inside `{{...}}` / `expr(...)` or as a bare slot).
fn row_references_field(row_obj: &Map<String, Value>, field: &str) -> bool {
    for key in ["title", "subtitle", "trailing", "badge", "progress"] {
        if let Some(tmpl) = row_obj.get(key).and_then(Value::as_str) {
            if template_references_field(tmpl, field) {
                return true;
            }
        }
    }
    false
}

fn template_references_field(tmpl: &str, field: &str) -> bool {
    let trimmed = tmpl.trim();
    if trimmed == field || trimmed == format!("item.{field}") {
        return true;
    }
    if let Some(inner) = trimmed
        .strip_prefix("expr(")
        .and_then(|s| s.strip_suffix(')'))
    {
        return expr_contains_ident(inner, field);
    }
    let mut rest = tmpl;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        if let Some(end) = after.find("}}") {
            if expr_contains_ident(&after[..end], field) {
                return true;
            }
            rest = &after[end + 2..];
        } else {
            break;
        }
    }
    false
}

fn expr_contains_ident(expr: &str, target: &str) -> bool {
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    let mut current = String::new();
    let mut prev_non_ident: Option<char> = None;

    for ch in expr.chars() {
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            if current == target && prev_non_ident != Some('(') {
                return true;
            }
            current.clear();
            in_quote = Some(ch);
            prev_non_ident = Some(ch);
            continue;
        }
        if ch.is_alphanumeric() || ch == '_' {
            current.push(ch);
        } else {
            if current == target && ch != '(' {
                return true;
            }
            current.clear();
            prev_non_ident = Some(ch);
        }
    }
    current == target
}

/// Rewrite display-string leaves (`title`/`subtitle`/`trailing`/`badge`) inside an
/// item template (skipping `empty_state` static copy).
fn rewrite_display_nodes(node: &mut Value, index: &SchemaIndex, entity: &str) -> bool {
    let mut changed = false;
    match node {
        Value::Object(map) => {
            for (key, value) in map.iter_mut() {
                if key == "empty_state" {
                    continue;
                }
                if matches!(key.as_str(), "title" | "subtitle" | "trailing" | "badge") {
                    if let Some(template) = value.as_str() {
                        let rewritten = rewrite_display_template(template, index, entity);
                        if rewritten != template {
                            *value = Value::String(rewritten);
                            changed = true;
                        }
                    }
                } else if rewrite_display_nodes(value, index, entity) {
                    changed = true;
                }
            }
        }
        Value::Array(items) => {
            for item in items.iter_mut() {
                if rewrite_display_nodes(item, index, entity) {
                    changed = true;
                }
            }
        }
        _ => {}
    }
    changed
}

/// Replace standalone `{{item.<field>}}` / `{{<field>}}` tokens (or exact bare field
/// slots) for bool, bounded scale, and localized enum fields.
fn rewrite_display_template(template: &str, index: &SchemaIndex, entity: &str) -> String {
    let trimmed = template.trim();
    if !trimmed.is_empty() && !trimmed.contains("{{") && !trimmed.starts_with("expr(") {
        let rewritten = rewrite_inner(trimmed, index, entity);
        if rewritten != trimmed {
            return format!("{{{{{rewritten}}}}}");
        }
        return template.to_string();
    }

    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];
        if let Some(end) = after_open.find("}}") {
            let inner = after_open[..end].trim();
            out.push_str("{{");
            out.push_str(&rewrite_inner(inner, index, entity));
            out.push_str("}}");
            rest = &after_open[end + 2..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

fn rewrite_inner(inner: &str, index: &SchemaIndex, entity: &str) -> String {
    let Some(field) = parse_item_field(inner) else {
        return inner.to_string();
    };
    let Some(info) = index.field(entity, &field) else {
        return inner.to_string();
    };
    match info.ftype.as_str() {
        "bool" | "boolean" => {
            let label = resolve_field_label(index, entity, &field, Some(info));
            let (true_word, false_word) = bool_status_words(&field, &label);
            format!(
                "if(item.{field}, \"{}\", \"{}\")",
                escape_expr_string(&true_word),
                escape_expr_string(&false_word)
            )
        }
        "number" | "integer" | "float" if is_scale_field(info, &field, index, entity) => {
            let label = resolve_field_label(index, entity, &field, Some(info));
            let prefix = scale_prefix(&label);
            let max = info.max.map(format_number).unwrap_or_default();
            format!(
                "concat(\"{} \", item.{field}, \"/{max}\")",
                escape_expr_string(&prefix)
            )
        }
        "enum" => rewrite_enum_expr(&field, info, index).unwrap_or_else(|| inner.to_string()),
        _ => inner.to_string(),
    }
}

fn rewrite_enum_expr(field: &str, info: &FieldInfo, index: &SchemaIndex) -> Option<String> {
    let allow_cjk_dict = index.island_has_cjk || info.label.as_deref().is_some_and(has_cjk);
    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut seen = BTreeSet::new();

    for val in &info.enum_values {
        if !seen.insert(val.clone()) {
            continue;
        }
        let mapped = info.enum_labels.get(val).cloned().or_else(|| {
            if allow_cjk_dict {
                common_chinese_enum_label(val).map(str::to_string)
            } else {
                None
            }
        });
        if let Some(lbl) = mapped {
            if lbl != *val {
                pairs.push((val.clone(), lbl));
            }
        }
    }
    for (val, lbl) in &info.enum_labels {
        if seen.insert(val.clone()) && lbl != val {
            pairs.push((val.clone(), lbl.clone()));
        }
    }

    if pairs.is_empty() || pairs.len() > MAX_REWRITTEN_ENUM_OPTIONS {
        return None;
    }

    let mut expr = format!("item.{field}");
    for (raw_val, display_label) in pairs.iter().rev() {
        expr = format!(
            "if(item.{field} == \"{}\", \"{}\", {expr})",
            escape_expr_string(raw_val),
            escape_expr_string(display_label)
        );
    }
    Some(expr)
}

fn common_chinese_enum_label(raw: &str) -> Option<&'static str> {
    let lowered = raw.trim().to_ascii_lowercase();
    Some(match lowered.as_str() {
        "expense" => "支出",
        "income" => "收入",
        "any" => "不限",
        "all" => "全部",
        "none" => "无",
        "spring" => "春季",
        "summer" => "夏季",
        "autumn" | "fall" => "秋季",
        "winter" => "冬季",
        "high" => "高",
        "medium" | "mid" => "中",
        "low" => "低",
        "urgent" => "紧急",
        "normal" => "普通",
        "pending" => "待处理",
        "reviewed" => "已复盘",
        "in_progress" | "in-progress" | "doing" | "ongoing" => "进行中",
        "todo" | "to_do" => "待办",
        "done" | "completed" | "complete" => "已完成",
        "cancelled" | "canceled" => "已取消",
        "active" => "进行中",
        "archived" => "已归档",
        "paused" => "已暂停",
        "planned" => "计划中",
        "daily" => "每日",
        "weekly" => "每周",
        "monthly" => "每月",
        "yearly" | "annual" => "每年",
        "yes" => "是",
        "no" => "否",
        _ => return None,
    })
}

fn is_valid_ident(token: &str) -> bool {
    let mut chars = token.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_alphabetic() || first == '_') && chars.all(|c| c.is_alphanumeric() || c == '_')
}

/// Recognizes both `item.<field>` and bare `<field>` identifiers inside `{{...}}`.
fn parse_item_field(inner: &str) -> Option<String> {
    let trimmed = inner.trim();
    if let Some(rest) = trimmed.strip_prefix("item.") {
        if is_valid_ident(rest) {
            return Some(rest.to_string());
        }
        return None;
    }
    if matches!(
        trimmed,
        "state" | "params" | "args" | "form" | "queries" | "item" | "true" | "false" | "null"
    ) {
        return None;
    }
    if is_valid_ident(trimmed) {
        return Some(trimmed.to_string());
    }
    None
}

fn bool_status_words(field: &str, label: &str) -> (String, String) {
    // Check-in semantics: visited/check-in/done-ish fields read as 打卡.
    if is_checkin_field(field) {
        return ("已打卡".to_string(), "未打卡".to_string());
    }
    let label = label.trim();
    if let Some(rest) = label.strip_prefix("是否") {
        let _ = rest;
        return ("是".to_string(), "否".to_string());
    }
    if let Some(rest) = label.strip_prefix("已") {
        // 已打卡 -> ("已打卡", "未打卡")
        return (label.to_string(), format!("未{rest}"));
    }
    if label.starts_with("有") {
        return ("有".to_string(), "无".to_string());
    }
    if !label.is_empty() {
        return (label.to_string(), format!("未{label}"));
    }
    ("是".to_string(), "否".to_string())
}

/// Resolve the Chinese display label for a field: curated schema label wins,
/// then the common-field dictionary, then a safe Chinese type fallback that
/// never leaks the raw English key.
fn resolve_field_label(
    index: &SchemaIndex,
    entity: &str,
    field: &str,
    info: Option<&FieldInfo>,
) -> String {
    if let Some(label) = info.and_then(|i| i.label.as_deref()) {
        if !label.trim().is_empty() {
            return label.trim().to_string();
        }
    }
    if let Some(dict) = dictionary_field_label(field) {
        return dict.to_string();
    }
    let ftype = info.map(|i| i.ftype.as_str()).unwrap_or("text");
    let entity_name = index
        .entities
        .get(entity)
        .map(|e| e.name.as_str())
        .filter(|n| !n.is_empty() && *n != entity)
        .unwrap_or("");
    let type_word = match ftype {
        "number" | "integer" | "float" => "数值",
        "bool" | "boolean" => "开关",
        "enum" | "select" | "choice" => "选项",
        "date" | "datetime" | "time" | "timestamp" => "日期",
        _ => "内容",
    };
    if entity_name.is_empty() {
        format!("{type_word}信息")
    } else {
        format!("{entity_name}{type_word}")
    }
}

/// Common AI-generated field keys -> curated Chinese labels. Matching is
/// case-insensitive and strips `is_`/`has_` prefixes where appropriate.
fn dictionary_field_label(field: &str) -> Option<&'static str> {
    let key = field.to_ascii_lowercase();
    let normalized = key
        .strip_prefix("is_")
        .or_else(|| key.strip_prefix("has_"))
        .unwrap_or(&key);
    Some(match normalized {
        "title" | "name" | "full_name" | "label" => "名称",
        "destination" => "目的地",
        "country" | "region" => "国家或地区",
        "season" => "季节",
        "topic" | "subject" => "主题",
        "place" | "location" | "address" | "addr" | "city" | "spot" => "地点",
        "desire" | "wish" | "wishing" | "aspiration" => "想去程度",
        "level" | "score" | "rating" | "rate" | "degree" | "stars" | "star" | "grade" | "rank"
        | "quality" => "程度",
        "done" | "completed" | "complete" | "finished" | "finish" | "achieved" | "accomplished" => {
            "完成"
        }
        "checked" | "check" | "check_in" | "checkin" | "checked_in" | "visited" | "visit"
        | "attended" | "logged" => "打卡",
        "note" | "notes" | "remark" | "remarks" | "comment" | "comments" | "memo" | "memos"
        | "description" | "desc" | "detail" | "details" | "content" | "summary" => "备注",
        "date" | "day" | "when" | "due_date" | "deadline" => "日期",
        "time" | "hour" | "at_time" => "时间",
        "amount" | "money" | "price" | "cost" | "fee" | "budget" | "total" | "value" => "金额",
        "category" | "cat" | "category_id" | "group" => "分类",
        "status" | "state" | "stage" | "progress" => "状态",
        "kind" | "type" | "category_type" => "类型",
        "count" | "quantity" | "qty" | "num" | "number" => "数量",
        "duration" | "length" | "minutes" | "hours" => "时长",
        "url" | "link" | "website" => "链接",
        "phone" | "mobile" | "tel" => "电话",
        "email" | "mail" => "邮箱",
        "color" | "colour" => "颜色",
        "icon" | "emoji" => "图标",
        "priority" | "importance" => "优先级",
        "tags" | "tag" => "标签",
        "image" | "photo" | "picture" | "avatar" => "图片",
        _ => return None,
    })
}

/// Whether a field key denotes a check-in / completion toggle.
fn is_checkin_field(field: &str) -> bool {
    let key = field.to_ascii_lowercase();
    matches!(
        key.as_str(),
        "done"
            | "is_done"
            | "completed"
            | "is_completed"
            | "complete"
            | "finished"
            | "checked"
            | "is_checked"
            | "check"
            | "check_in"
            | "checkin"
            | "checked_in"
            | "visited"
            | "is_visited"
            | "attended"
    )
}

/// Preferred scale-field keys when the schema label carries no scale hint.
const SCALE_KEYS: &[&str] = &[
    "desire",
    "wish",
    "rating",
    "score",
    "degree",
    "stars",
    "star",
    "level",
    "grade",
    "rank",
    "quality",
    "satisfaction",
];

fn is_scale_field(info: &FieldInfo, field: &str, index: &SchemaIndex, entity: &str) -> bool {
    if info.ftype != "number" && info.ftype != "integer" && info.ftype != "float" {
        return false;
    }
    let label = resolve_field_label(index, entity, field, Some(info));
    let label_hint = label.contains('（')
        || label.contains('(')
        || label.contains("程度")
        || label.contains("评分")
        || label.contains("打分")
        || label.contains("星级")
        || label.contains("星")
        || label.contains("刻度");
    if label_hint && info.max.is_some() {
        return true;
    }
    let key = field.to_ascii_lowercase();
    let normalized = key.strip_prefix("is_").unwrap_or(&key);
    if SCALE_KEYS.contains(&normalized) && info.max.is_some() {
        return true;
    }
    // Small bounded integer range (e.g. 1..=5) is a degree/scale even when the
    // AI emitted no label at all. Wide ranges (amounts, ages) stay plain.
    if let (Some(min), Some(max)) = (info.min, info.max) {
        let integer_bounds = min.fract() == 0.0 && max.fract() == 0.0;
        if integer_bounds && min >= 0.0 && max <= 10.0 && max - min >= 1.0 && max - min <= 9.0 {
            return true;
        }
    }
    false
}

/// Find the first scale field of an entity (preferring semantic keys).
fn find_scale_field(index: &SchemaIndex, entity: &str) -> Option<String> {
    let info = index.entities.get(entity)?;
    let mut fallback: Option<String> = None;
    for (field, field_info) in &info.fields {
        if !is_scale_field(field_info, field, index, entity) {
            continue;
        }
        let key = field.to_ascii_lowercase();
        let normalized = key.strip_prefix("is_").unwrap_or(&key);
        if SCALE_KEYS.contains(&normalized) {
            return Some(field.clone());
        }
        fallback.get_or_insert_with(|| field.clone());
    }
    fallback
}

/// Find the check-in bool field for an entity: prefer a field that an existing
/// row `update_record` action flips to true, then schema check-in-like bool keys.
fn resolve_checkin_field(root: &Value, index: &SchemaIndex, entity: &str) -> Option<String> {
    if let Some(actions) = root.get("actions").and_then(Value::as_object) {
        for action in actions.values() {
            let Some(steps) = action.get("steps").and_then(Value::as_array) else {
                continue;
            };
            for step in steps {
                if step.get("op").and_then(Value::as_str) != Some("update_record") {
                    continue;
                }
                if step.get("entity").and_then(Value::as_str) != Some(entity) {
                    continue;
                }
                let Some(data) = step.get("data").and_then(Value::as_object) else {
                    continue;
                };
                for (field, value) in data {
                    let flips_true = value == &Value::Bool(true)
                        || value
                            .as_str()
                            .is_some_and(|s| s.eq_ignore_ascii_case("true"));
                    if flips_true && is_checkin_field(field) {
                        return Some(field.clone());
                    }
                }
                for (field, value) in data {
                    let flips_true = value == &Value::Bool(true)
                        || value
                            .as_str()
                            .is_some_and(|s| s.eq_ignore_ascii_case("true"));
                    if flips_true
                        && index
                            .field(entity, field)
                            .is_some_and(|i| i.ftype == "bool" || i.ftype == "boolean")
                    {
                        return Some(field.clone());
                    }
                }
            }
        }
    }
    let info = index.entities.get(entity)?;
    for preferred in [
        "visited",
        "check_in",
        "checkin",
        "done",
        "is_done",
        "checked",
        "completed",
    ] {
        if info.fields.contains_key(preferred) && info.fields[preferred].ftype.starts_with("bool") {
            return Some(preferred.to_string());
        }
    }
    info.fields
        .iter()
        .find(|(f, i)| i.ftype.starts_with("bool") && is_checkin_field(f))
        .map(|(f, _)| f.clone())
}

/// An existing actions-table check-in binding discovered for the card path.
struct CheckinBinding {
    action_id: String,
    /// Param key the action reads from `record_id` (e.g. `id` for `args.id`).
    arg_key: String,
    field: String,
}

fn find_checkin_binding(root: &Value, index: &SchemaIndex, entity: &str) -> Option<CheckinBinding> {
    let field = resolve_checkin_field(root, index, entity)?;
    if let Some(actions) = root.get("actions").and_then(Value::as_object) {
        for (action_id, action) in actions {
            let Some(steps) = action.get("steps").and_then(Value::as_array) else {
                continue;
            };
            for step in steps {
                if step.get("op").and_then(Value::as_str) != Some("update_record") {
                    continue;
                }
                if step.get("entity").and_then(Value::as_str) != Some(entity) {
                    continue;
                }
                // Ignore form-submit actions (which read `form.*` drafts).
                let uses_form_rid = step
                    .get("record_id")
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.contains("form."));
                let uses_form_data =
                    step.get("data")
                        .and_then(Value::as_object)
                        .is_some_and(|data| {
                            data.values()
                                .any(|v| v.as_str().is_some_and(|s| s.contains("form.")))
                        });
                if uses_form_rid || uses_form_data {
                    continue;
                }
                let flips_field = step
                    .get("data")
                    .and_then(Value::as_object)
                    .is_some_and(|data| {
                        data.get(&field).is_some_and(|v| {
                            v == &Value::Bool(true)
                                || v.as_str().is_some_and(|s| s.eq_ignore_ascii_case("true"))
                        })
                    });
                if !flips_field {
                    continue;
                }
                let arg_key = step
                    .get("record_id")
                    .and_then(Value::as_str)
                    .and_then(|expr| expr.strip_prefix("args."))
                    .unwrap_or("record_id")
                    .to_string();
                return Some(CheckinBinding {
                    action_id: action_id.clone(),
                    arg_key,
                    field,
                });
            }
        }
    }
    // Schema-only check-in field: synthesize `it114_checkin_<slug>`.
    Some(CheckinBinding {
        action_id: String::new(),
        arg_key: "record_id".to_string(),
        field,
    })
}

fn scale_prefix(label: &str) -> String {
    let cut = label
        .find('（')
        .or_else(|| label.find('('))
        .unwrap_or(label.len());
    let prefix = label[..cut].trim();
    if prefix.is_empty() {
        label.trim().to_string()
    } else {
        prefix.to_string()
    }
}

fn placeholder_for(info: &FieldInfo, label: &str) -> String {
    match info.ftype.as_str() {
        "number" | "integer" | "float" => match (info.min, info.max) {
            (Some(min), Some(max)) => format!("{}–{}", format_number(min), format_number(max)),
            _ => format!("请输入{label}"),
        },
        "bool" | "boolean" => format!("请选择{label}"),
        _ => format!("请输入{label}"),
    }
}

/// Rewrite legacy `item.id` references to the real hydrated row key `item._id`,
/// respecting identifier boundaries (so `item.identifier` is untouched).
fn rewrite_item_id(raw: &str) -> String {
    const NEEDLE: &str = "item.id";
    let mut out = String::with_capacity(raw.len() + 3);
    let mut rest = raw;
    while let Some(pos) = rest.find(NEEDLE) {
        let after = pos + NEEDLE.len();
        let next_char = rest[after..].chars().next();
        let after_boundary = next_char.is_none_or(|c| !c.is_alphanumeric() && c != '_');
        let prev_char = if pos > 0 {
            rest[..pos].chars().next_back()
        } else {
            None
        };
        let before_boundary = prev_char.is_none_or(|c| !c.is_alphanumeric() && c != '_');
        out.push_str(&rest[..pos]);
        if after_boundary && before_boundary {
            out.push_str("item._id");
        } else {
            out.push_str(NEEDLE);
        }
        rest = &rest[after..];
    }
    out.push_str(rest);
    out
}

fn icon_for(action: &str, label: &str) -> &'static str {
    let haystack = format!("{action} {label}").to_lowercase();
    if haystack.contains("delete")
        || haystack.contains("删除")
        || haystack.contains("trash")
        || haystack.contains("remove")
    {
        "trash"
    } else if haystack.contains("check")
        || haystack.contains("打卡")
        || haystack.contains("complete")
        || haystack.contains("done")
        || haystack.contains("完成")
        || haystack.contains("finish")
    {
        "checkmark.circle"
    } else if haystack.contains("edit") || haystack.contains("编辑") || haystack.contains("修改")
    {
        "pencil"
    } else {
        "ellipsis.circle"
    }
}

fn sanitize(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn format_number(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

fn escape_expr_string(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}
