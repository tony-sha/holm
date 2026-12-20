//! Five-stage Query DAG pipeline, flat Arena `ResolvedViewTree` builder, and declarative Action executor for Holm.

pub mod action;
pub mod arena;
pub mod error;
pub mod menubar;
pub mod query;
pub mod value;

pub use action::{
    execute_action, ActionOutcome, ActionRequest, NavigationInstruction, ToastEffect,
};
pub use arena::{
    build_resolved_arena, build_resolved_arena_with_queries, ChartPoint, DiffStatus, FlatNodeKind,
    FlatResolvedNode, ResolvedActionBinding, ResolvedArena,
};
pub use error::{RuntimeError, StorageErrorKind};
pub use holm_expr::{EvalClock, RefreshPolicy};
pub use holm_ir::HolmValue;
pub use menubar::{extract_menubar_snapshot, MenuBarSnapshot, MAX_MENUBAR_PILL_CHARS};
pub use query::{
    build_index_pushdown_filter, evaluate_queries, query_output_columns, topological_query_order,
    EvaluatedQueries, DEFAULT_QUERY_LIMIT,
};
pub use value::{
    coerce_and_validate_field, entity_field_defaults, entity_index_binding, expr_map_to_holm,
    expr_to_holm, holm_map_to_expr, holm_to_expr, holm_to_storage_json, hydrate_record,
    ir_entity_binding, json_to_holm, resolve_view_state, validate_clock, value_matches_field_type,
};
