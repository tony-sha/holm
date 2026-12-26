use std::collections::BTreeSet;

use holm_expr::{parse_expr, Expr, ExprValue};
use holm_ir::{ActionStep, FormMode, IslandIr, ViewNode, ViewNodeKind};

use crate::diagnostic::DiagnosticError;

/// Maximum allowed view tree nesting depth.
pub const MAX_UI_TREE_DEPTH: usize = 12;

/// Runs Gate 4: cross-platform UX guardrails (no nested Lists, mandatory non-empty `empty_state`,
/// UI tree depth <= 12, Create Form required field coverage, and non-L3 non-empty island protection).
pub fn run_gate4(
    base_ir: Option<&IslandIr>,
    candidate_ir: &IslandIr,
    errors: &mut Vec<DiagnosticError>,
) {
    let mut total_display_nodes = 0usize;
    let mut total_entry_nodes = 0usize;

    for (view_id, root) in &candidate_ir.views {
        if base_ir.is_some() {
            if let ViewNodeKind::Page { children, .. } = &root.kind {
                if children.is_empty() {
                    errors.push(DiagnosticError::sanitized(
                        4,
                        format!("views.{view_id}.children"),
                        "empty_page_children",
                        "at least one visible block in Page.children",
                        "0 children",
                        "页面至少需要保留一个内容区块",
                    ));
                }
            }
        }
        walk_view_gate4(
            view_id,
            root,
            1,
            false,
            candidate_ir,
            &mut total_display_nodes,
            &mut total_entry_nodes,
            errors,
        );
    }

    // Non-L3 modifications must not strip out all data display or all input/action entry points.
    if base_ir.is_some() && (total_display_nodes == 0 || total_entry_nodes == 0) {
        errors.push(DiagnosticError::sanitized(
            4,
            "views",
            "empty_island_ux",
            "at least one data display primitive and one input/action entry primitive",
            format!("display={total_display_nodes}, entry={total_entry_nodes}"),
            "Keep at least one data display view and one input/action entry point when modifying an island",
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_view_gate4(
    view_id: &str,
    node: &ViewNode,
    depth: usize,
    inside_list: bool,
    ir: &IslandIr,
    display_count: &mut usize,
    entry_count: &mut usize,
    errors: &mut Vec<DiagnosticError>,
) {
    let path = format!("views.{view_id}.{}", node.id);

    if depth > MAX_UI_TREE_DEPTH {
        errors.push(DiagnosticError::sanitized(
            4,
            &path,
            "ui_tree_too_deep",
            format!("depth <= {MAX_UI_TREE_DEPTH}"),
            format!("depth == {depth}"),
            "Flatten nested containers so UI tree depth stays within 12 levels",
        ));
    }

    match &node.kind {
        ViewNodeKind::List {
            item_template,
            empty_state,
            ..
        } => {
            *display_count += 1;
            if inside_list {
                errors.push(DiagnosticError::sanitized(
                    4,
                    &path,
                    "nested_list",
                    "non-nested List",
                    "List inside List",
                    "Lists cannot be nested inside another List",
                ));
            }
            match &empty_state.kind {
                ViewNodeKind::EmptyState { title, .. } if !title.trim().is_empty() => {}
                ViewNodeKind::EmptyState { .. } => errors.push(DiagnosticError::sanitized(
                    4,
                    format!("{path}.empty_state.title"),
                    "missing_list_empty_state",
                    "non-empty EmptyState title",
                    "blank title",
                    "Provide a clear `empty_state` with a non-empty `title` for every List",
                )),
                other => errors.push(DiagnosticError::sanitized(
                    4,
                    format!("{path}.empty_state"),
                    "missing_list_empty_state",
                    "empty_state node",
                    other.type_name(),
                    "`List.empty_state` must be an `empty_state` primitive",
                )),
            }

            walk_view_gate4(
                view_id,
                item_template,
                depth + 1,
                true,
                ir,
                display_count,
                entry_count,
                errors,
            );
            walk_view_gate4(
                view_id,
                empty_state,
                depth + 1,
                true,
                ir,
                display_count,
                entry_count,
                errors,
            );
        }
        ViewNodeKind::Form {
            entity,
            mode,
            submit_action,
            children,
            ..
        } => {
            *entry_count += 1;
            if *mode == FormMode::Create {
                if let Some(entity_spec) = ir.schema.entities.get(entity) {
                    let mut covered_fields = BTreeSet::new();
                    collect_form_fields(node, &mut covered_fields);
                    for (field_name, field_spec) in &entity_spec.fields {
                        if field_spec.required
                            && field_spec.default.is_none()
                            && !field_spec.system
                            && !covered_fields.contains(field_name)
                            && !submit_action_provides_non_null_value(
                                ir,
                                submit_action,
                                entity,
                                field_name,
                            )
                        {
                            errors.push(DiagnosticError::sanitized(
                                4,
                                &path,
                                "create_form_missing_required_field",
                                format!("FieldInput covering required field `{field_name}`"),
                                "missing FieldInput",
                                "Include a `field_input` for every required field without a default in Create forms",
                            ));
                        }
                    }
                }
            }
            for child in children {
                walk_view_gate4(
                    view_id,
                    child,
                    depth + 1,
                    inside_list,
                    ir,
                    display_count,
                    entry_count,
                    errors,
                );
            }
        }
        ViewNodeKind::Chart { .. }
        | ViewNodeKind::ProgressBar { .. }
        | ViewNodeKind::MetricGrid { .. }
        | ViewNodeKind::MetricCard { .. }
        | ViewNodeKind::RecordRow { .. }
        | ViewNodeKind::ImagePinboard { .. }
        | ViewNodeKind::Filmstrip { .. }
        | ViewNodeKind::CompareSlider { .. }
        | ViewNodeKind::VisualPlot { .. }
        | ViewNodeKind::PebbleJar { .. }
        | ViewNodeKind::LivingScene { .. }
        | ViewNodeKind::CreativeCanvas { .. } => {
            *display_count += 1;
            for (_, child) in node.all_child_nodes() {
                walk_view_gate4(
                    view_id,
                    child,
                    depth + 1,
                    inside_list,
                    ir,
                    display_count,
                    entry_count,
                    errors,
                );
            }
        }
        ViewNodeKind::Button { .. }
        | ViewNodeKind::IconButton { .. }
        | ViewNodeKind::ChipItem { .. }
        | ViewNodeKind::SearchBar { .. }
        | ViewNodeKind::SegmentedControl { .. }
        | ViewNodeKind::TactileDial { .. } => {
            *entry_count += 1;
            for (_, child) in node.all_child_nodes() {
                walk_view_gate4(
                    view_id,
                    child,
                    depth + 1,
                    inside_list,
                    ir,
                    display_count,
                    entry_count,
                    errors,
                );
            }
        }
        _ => {
            for (_, child) in node.all_child_nodes() {
                walk_view_gate4(
                    view_id,
                    child,
                    depth + 1,
                    inside_list,
                    ir,
                    display_count,
                    entry_count,
                    errors,
                );
            }
        }
    }
}

fn collect_form_fields(node: &ViewNode, out: &mut BTreeSet<String>) {
    if let ViewNodeKind::FieldInput { field, .. } = &node.kind {
        out.insert(field.clone());
    }
    for (_, child) in node.all_child_nodes() {
        collect_form_fields(child, out);
    }
}

fn submit_action_provides_non_null_value(
    ir: &IslandIr,
    submit_action: &str,
    entity: &str,
    field_name: &str,
) -> bool {
    let Some(action_def) = ir.actions.get(submit_action) else {
        return false;
    };
    steps_provide_non_null_insert_field(&action_def.steps, entity, field_name)
}

fn steps_provide_non_null_insert_field(
    steps: &[ActionStep],
    entity: &str,
    field_name: &str,
) -> bool {
    for step in steps {
        match step {
            ActionStep::InsertRecord {
                entity: step_entity,
                data,
            } if step_entity == entity => {
                if let Some(expr_str) = data.get(field_name) {
                    if expr_str_is_guaranteed_non_null(expr_str) {
                        return true;
                    }
                }
            }
            ActionStep::Branch {
                then, else_steps, ..
            } if (steps_provide_non_null_insert_field(then, entity, field_name)
                || steps_provide_non_null_insert_field(else_steps, entity, field_name)) =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}

fn expr_str_is_guaranteed_non_null(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let inner = trimmed
        .strip_prefix("{{")
        .and_then(|s| s.strip_suffix("}}"))
        .map(str::trim)
        .unwrap_or(trimmed);
    let Ok(expr) = parse_expr(inner) else {
        return false;
    };
    expr_ast_is_guaranteed_non_null(&expr)
}

fn expr_ast_is_guaranteed_non_null(expr: &Expr) -> bool {
    match expr {
        Expr::Literal(v) => !matches!(v, ExprValue::Null),
        Expr::Call { name, args } => match name.as_str() {
            "now" | "today" => args.is_empty(),
            "coalesce" => args.iter().any(expr_ast_is_guaranteed_non_null),
            "if" => {
                args.len() == 3
                    && expr_ast_is_guaranteed_non_null(&args[1])
                    && expr_ast_is_guaranteed_non_null(&args[2])
            }
            _ => false,
        },
        _ => false,
    }
}
