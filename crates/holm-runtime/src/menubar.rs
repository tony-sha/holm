use std::collections::{BTreeMap, HashSet};

use holm_expr::{analyze_template, eval_template, EvalClock, EvalLevel, RowEvalContext};
use holm_ir::{HolmValue, IslandIr};
use holm_storage::HolmStorage;
use serde::{Deserialize, Serialize};

use crate::arena::{build_resolved_arena_with_queries, FlatNodeKind, ResolvedArena};
use crate::error::RuntimeError;
use crate::query::evaluate_queries;
use crate::value::{holm_map_to_expr, resolve_view_state, validate_clock};

/// Maximum number of characters kept when compacting a fallback `MetricCard` pill label.
pub const MAX_MENUBAR_PILL_CHARS: usize = 18;

/// Flat, FFI-ready snapshot for the macOS Menu Bar micro-view and popover.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MenuBarSnapshot {
    pub island_id: String,
    pub island_name: String,
    pub accent: String,
    pub sf_symbol: String,
    pub pill_icon: Option<String>,
    pub pill_text: String,
    pub arena: ResolvedArena,
}

#[derive(Debug, Deserialize)]
struct IntegrationsSpec {
    #[serde(default)]
    menubar_pill: Option<MenuBarPillSpec>,
}

#[derive(Debug, Deserialize)]
struct MenuBarPillSpec {
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    template: Option<String>,
}

/// Evaluates `home` with `view_state` and extracts a [`MenuBarSnapshot`] for the Menu Bar pill & popover.
///
/// Resolution priority for `(pill_icon, pill_text)`:
/// 1. Explicit `integrations.menubar_pill` (`icon` + evaluated `template` when non-empty).
/// 2. Fallback: first `FlatNodeKind::MetricCard` in pre-order traversal of `home`, compacted and
///    truncated to 18 characters (preserving trailing units), with `pill_icon = None`.
/// 3. Final fallback when no `MetricCard` exists: `ir.meta.name` with `pill_icon = None`.
pub fn extract_menubar_snapshot(
    ir: &IslandIr,
    storage: &HolmStorage,
    island_id: &str,
    view_state: &BTreeMap<String, HolmValue>,
    clock: EvalClock,
    snapshot_seq: u64,
) -> Result<MenuBarSnapshot, RuntimeError> {
    validate_clock(clock)?;

    let home_view = ir
        .views
        .get("home")
        .ok_or_else(|| RuntimeError::ViewNotFound {
            view_id: "home".to_string(),
        })?;

    let route_params = BTreeMap::new();
    let evaluated = evaluate_queries(ir, storage, island_id, view_state, &route_params, clock)?;
    let mut arena = build_resolved_arena_with_queries(
        ir,
        storage,
        island_id,
        home_view,
        &evaluated,
        view_state,
        &route_params,
        clock,
        snapshot_seq,
        None,
    )?;

    let effective_state = resolve_view_state(&ir.state, view_state);
    let mut row_ctx = RowEvalContext::new(clock);
    row_ctx.state = holm_map_to_expr(&effective_state)?;
    row_ctx.queries = evaluated.scalar_by_query.clone();

    let (pill_icon, pill_text) = match try_eval_explicit_pill(ir, &row_ctx, &mut arena) {
        Some(pair) => pair,
        None => (None, fallback_pill_text(ir, &arena)),
    };

    Ok(MenuBarSnapshot {
        island_id: island_id.to_string(),
        island_name: ir.meta.name.clone(),
        accent: ir.meta.accent.clone(),
        sf_symbol: ir.meta.icon.clone(),
        pill_icon,
        pill_text,
        arena,
    })
}

fn try_eval_explicit_pill(
    ir: &IslandIr,
    row_ctx: &RowEvalContext,
    arena: &mut ResolvedArena,
) -> Option<(Option<String>, String)> {
    let raw_integrations = ir.integrations.as_deref()?;
    let spec: IntegrationsSpec = serde_json::from_str(raw_integrations).ok()?;
    let pill = spec.menubar_pill?;
    let template = pill.template.as_deref()?.trim();
    if template.is_empty() {
        return None;
    }

    let rendered = eval_template(template, row_ctx).ok()?;
    let trimmed = rendered.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Ok(analysis) = analyze_template(template, EvalLevel::Row) {
        arena.refresh_policy = arena.refresh_policy.merge(analysis.refresh_policy);
    }

    let pill_icon = pill
        .icon
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    Some((pill_icon, trimmed.to_string()))
}

fn fallback_pill_text(ir: &IslandIr, arena: &ResolvedArena) -> String {
    if let Some(raw_value) = find_first_metric_card_value(arena) {
        let compacted = compact_and_truncate_pill_text(raw_value, MAX_MENUBAR_PILL_CHARS);
        if !compacted.is_empty() {
            return compacted;
        }
    }
    ir.meta.name.clone()
}

fn find_first_metric_card_value(arena: &ResolvedArena) -> Option<&str> {
    let mut visited = HashSet::new();
    let mut stack = vec![arena.root_index];

    while let Some(idx) = stack.pop() {
        if !visited.insert(idx) {
            continue;
        }
        let Some(node) = arena.nodes.get(idx as usize) else {
            continue;
        };
        if let FlatNodeKind::MetricCard { value, .. } = &node.kind {
            return Some(value.as_str());
        }
        // Push children in reverse so pre-order visits left-to-right.
        for &child_idx in node.children_indices.iter().rev() {
            stack.push(child_idx);
        }
    }
    None
}

fn compact_and_truncate_pill_text(raw: &str, max_chars: usize) -> String {
    let compacted: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    let chars: Vec<char> = compacted.chars().collect();
    if chars.len() <= max_chars {
        return compacted;
    }
    if max_chars == 0 {
        return String::new();
    }
    if max_chars == 1 {
        return "…".to_string();
    }

    // Preserve a short trailing unit suffix (e.g. "mg", "天", "分钟", "%") when numeric digits precede it.
    let trailing_non_num_len = chars
        .iter()
        .rev()
        .take_while(|c| !c.is_ascii_digit() && **c != '.' && **c != ',')
        .count();
    let has_digit_before_unit = trailing_non_num_len > 0
        && trailing_non_num_len <= 6
        && trailing_non_num_len < chars.len()
        && chars[..chars.len() - trailing_non_num_len]
            .iter()
            .any(|c| c.is_ascii_digit());

    if has_digit_before_unit && max_chars > trailing_non_num_len + 1 {
        let prefix_len = max_chars - 1 - trailing_non_num_len;
        let mut out: String = chars[..prefix_len].iter().collect();
        out.push('…');
        out.extend(&chars[chars.len() - trailing_non_num_len..]);
        out
    } else {
        let mut out: String = chars[..max_chars - 1].iter().collect();
        out.push('…');
        out
    }
}
