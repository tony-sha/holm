//! Privacy-by-design Shaper context packing, local synthetic mock generation,
//! deterministic normalize / auto-repair layer, and inversion-of-control Step Loop state machine.

pub mod agent_tools;
pub mod aggregate_query;
pub mod amount_guard;
pub mod calendar;
pub mod context;
pub mod entry_context;
pub mod error;
pub mod metric_bindings;
pub mod normalize;
pub mod pin_lifecycle;
pub mod pin_widget;
pub mod routines;
pub mod shaper;
pub mod smart_form;
pub mod theme_normalize;

pub use agent_tools::{
    agent_tool_schemas, agent_tool_schemas_for_mode, agent_tool_schemas_json,
    agent_tool_schemas_json_for_mode, dispatch_agent_tool, format_memory_key_slug,
    get_ir_guide_slice, lookup_tool_meta, normalize_set_theme_args,
    normalize_set_theme_args_with_fallback, render_compact_tools_menu,
    render_compact_tools_menu_for_mode, text_contains_positive_amount_literal, undo_agent_action,
    AgentMarkdownConflictPolicy, AgentPendingItem, AgentToolContext, AgentToolMeta,
    AgentToolOutput, AgentToolProfile, AgentToolSideEffect, AgentToolState, AgentUndoEntry,
    AGENT_LOOP_PROMPT_TOKEN_LIMIT, AGENT_LOOP_SYSTEM_PROMPT, AGENT_TOOLS_SCHEMA_TOKEN_LIMIT,
    AGENT_TOOL_CATALOG, CORE_COMPACT_MENU_TOKEN_LIMIT, CORE_TOOLS_SCHEMA_TOKEN_LIMIT,
    FULL_COMPACT_MENU_TOKEN_LIMIT,
};
pub use amount_guard::{
    evaluate_amount_guard, final_already_asks_amount, is_capability_menu, text_has_amount,
    AmountGuardAction, AmountGuardDecision, AmountGuardRequest, CANONICAL_AMOUNT_QUESTION_EN,
    CANONICAL_AMOUNT_QUESTION_ZH,
};
pub use context::{
    append_other_islands_to_user_prompt, build_create_user_prompt, build_patch_user_prompt,
    collect_other_islands_catalog, estimate_tokens, generate_synthetic_samples,
    pack_other_islands_catalog_block, prune_ir_for_node, wants_cross_island, ActionBrief,
    AncestorStub, OtherIslandCatalogEntry, PackedIrContext, PromptPayload, PrunedIrContext,
    CROSS_ISLAND_SYNTAX_HINT, L3_CREATE_EXAMPLE_JSON, MAX_SYNTHETIC_SAMPLES,
    OTHER_ISLANDS_CATALOG_HEADER, OTHER_ISLANDS_CATALOG_TOKEN_LIMIT, PATCH_EXAMPLE_JSON,
    SHAPER_PROMPT_TOKEN_BASELINE, SHAPER_PROMPT_TOKEN_LIMIT, SHAPER_SYSTEM_PROMPT,
};
pub use entry_context::{
    allowed_tool_names_for_mode, build_session_entry_context, InjectedMemoryRef,
    SessionEntryContext, SessionEntryMode, SessionEntryRequest, ENTRY_BUDGET_CREATE_ISLAND,
    ENTRY_BUDGET_RECORD_FOCUS, ENTRY_BUDGET_SHAPE_ISLAND, ENTRY_BUDGET_SHAPE_NODE,
    ENTRY_BUDGET_TALK_BAR_ISLAND, ENTRY_BUDGET_TALK_BAR_TODAY,
};
pub use error::BridgeError;
pub use holm_ir::{UnsupportedAlternative, UnsupportedCapability};
pub use normalize::{
    auto_repair_candidate_ir, auto_repair_shape_json, normalize_output, normalize_value,
    redact_snippet_tokens, strip_markdown_json_fence, AppliedRepair, NormalizeContext,
    NormalizedOutput, MAX_DEGRADATION_NOTE_CHARS, MAX_REPAIRS_PER_ROUND,
    MAX_UNSUPPORTED_ALTERNATIVES,
};
pub use pin_widget::{prepare_pin_mini_widget, MiniWidgetKind, MiniWidgetPayload};
pub use routines::{dispatch_readonly_routine_tool, ROUTINE_READONLY_TOOLS};
pub use shaper::{
    HealLevel, ShapeMode, ShapeRequest, ShapeStep, ShaperSessionStore, StepAttemptTrace,
    TracedShapeStep, MAX_SHAPE_ATTEMPTS,
};
pub use smart_form::{
    build_smart_form_prompt_context, extract_smart_form_offline,
    validate_and_merge_smart_form_fill, SmartFormFieldSource, SmartFormFillResult, SmartFormMode,
    SmartFormQuickAdjustment, SMART_FORM_MEMORY_TOKEN_LIMIT,
};
pub use theme_normalize::{
    enforce_eink_mono_custom_design, heal_custom_theme_contrast, normalize_custom_theme_design,
    normalize_custom_theme_struct, normalize_hex_color, normalize_theme_object,
    THEME_SELECTION_GUIDE,
};
