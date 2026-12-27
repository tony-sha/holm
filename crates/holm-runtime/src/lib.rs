//! Five-stage Query DAG pipeline, flat Arena `ResolvedViewTree` builder, and declarative Action executor for Holm.

pub mod action;
pub mod agent_activity;
pub mod arena;
pub mod color_extract;
pub mod compat_item114;
pub mod dev_primitives;
pub mod dry_run_preview;
pub mod error;
pub mod evolution;
pub mod import;
pub mod markdown_interop;
pub mod menubar;
pub mod primitives_gamify;
pub mod primitives_media_v5;
pub mod primitives_space;
pub mod primitives_tactile;
pub mod primitives_time;
pub mod primitives_v10;
pub mod qa_engine;
pub mod query;
pub mod quick_capture;
pub mod reminders;
pub mod reorder;
pub mod schema_infer;
pub mod system_fields;
pub mod talk_intent;
pub mod value;

pub use action::{
    execute_action, ActionOutcome, ActionRequest, CrossIslandActionCapability,
    CrossIslandNavigation, CrossIslandStepOutcome, CrossIslandStepStatus, InsertedRecordRef,
    NavigationInstruction, ToastEffect, MAX_CROSS_ISLAND_DEPTH,
};
pub use agent_activity::{
    collect_recent_activity, redact_attachment_ids, AgentActivityItem, AgentActivityReport,
    DEFAULT_ACTIVITY_DAYS, DEFAULT_ACTIVITY_LIMIT, MAX_ACTIVITY_DAYS, MAX_ACTIVITY_LIMIT,
};
pub use arena::{
    build_resolved_arena, build_resolved_arena_with_queries, ChartPoint, ComparePairItem,
    CoverItem, DiffStatus, FilmstripItem, FlatNodeKind, FlatResolvedNode, HeatmapCell,
    KanbanColumnMeta, KanbanItem, MediaGalleryItem, PickerCandidate, PinboardPin, PlotBandRange,
    QuadrantPoint, ResolvedActionBinding, ResolvedArena, ResolvedPromptStarterItem, StampCell,
    TimelineEntry, CROSS_ISLAND_ENTITY_MISSING_CODE, CROSS_ISLAND_FIELD_MISSING_CODE,
    CROSS_ISLAND_SCHEMA_INCOMPATIBLE_CODE, CROSS_ISLAND_TARGET_MISSING_CODE,
};
pub use dev_primitives::{
    compute_text_diff, flatten_json_value, parse_json_tree, parse_log_level, parse_raw_log_stream,
    parse_unified_diff, resolve_interval_track, resolve_node_graph, resolve_static_log_entries,
    DiffLineKind, JsonValueKind, LogLevel, ResolvedArtifactCanvasItem, ResolvedArtifactCheckItem,
    ResolvedCodeDiff, ResolvedDiffLine, ResolvedIntervalEntry, ResolvedJsonTree,
    ResolvedJsonTreeNode, ResolvedLogStream, ResolvedLogStreamEntry, ResolvedNodeGraphEdge,
    ResolvedNodeGraphNode,
};
pub use dry_run_preview::{
    run_dry_run_preview, DryRunPreviewReport, EnumFilterMismatch, ViewHitSummary,
};
pub use error::{RuntimeError, StorageErrorKind};
pub use holm_expr::{EvalClock, RefreshPolicy};
pub use holm_ir::HolmValue;
pub use import::{
    auto_map_columns, build_column_mapping_sample, build_error_rows_subset, clean_number_str,
    decode_utf8_input, detect_format, parse_batch_bytes, parse_batch_input,
    parse_delimited_rfc4180, parse_json_rows, parse_timestamp_to_ms, resolve_column_mappings,
    revalidate_import_row, strip_utf8_bom, typed_row_to_storage_payload, validate_import_rows,
    BatchInputFormat, BatchParseResult, ColumnMappingSample, ImportError, ImportRowPreview,
    MAX_IMPORT_INPUT_BYTES, MAX_IMPORT_RECORDS, MAX_SMART_MAPPING_SAMPLE_ROWS,
    NON_UTF8_ERROR_MESSAGE,
};
pub use menubar::{extract_menubar_snapshot, MenuBarSnapshot, MAX_MENUBAR_PILL_CHARS};
pub use query::{
    build_index_pushdown_filter, evaluate_queries, query_output_columns, topological_query_order,
    EvaluatedQueries, QueryDegradation, QueryDegradationStatus, DEFAULT_QUERY_LIMIT,
};
pub use reminders::{
    build_reminder_deep_link, compute_reminder_dedup_key, compute_reminder_schedule,
    defer_for_quiet_hours, evaluate_threshold_reminders, reminder_identifier, validate_reminders,
    ReminderValidationError, ScheduledReminder, TriggeredReminder,
    AGENT_REMINDER_IDENTIFIER_PREFIX, DEFAULT_LEAD_TIME_HOUR, DEFAULT_LEAD_TIME_MINUTE,
    DEFAULT_SCHEDULE_HORIZON_DAYS, IOS_PENDING_NOTIFICATION_QUOTA, MAX_LEAD_DAYS,
    MAX_SCHEDULE_HORIZON_DAYS, REMINDER_IDENTIFIER_PREFIX, ROUTINE_REMINDER_IDENTIFIER_PREFIX,
};
pub use reorder::reorder_records;
pub use system_fields::{
    fill_system_fields_for_insert, fill_system_fields_for_insert_with_counters,
    fill_system_fields_json_for_insert,
};
pub use value::{
    coerce_and_validate_field, entity_field_defaults, entity_index_binding, expr_map_to_holm,
    expr_to_holm, holm_map_to_expr, holm_to_expr, holm_to_storage_json, hydrate_record,
    ir_entity_binding, json_to_holm, resolve_view_state, validate_clock, value_matches_field_type,
};
