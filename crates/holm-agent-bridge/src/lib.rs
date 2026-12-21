//! Privacy-by-design Shaper context packing, local synthetic mock generation,
//! deterministic normalize / auto-repair layer, and inversion-of-control Step Loop state machine.

pub mod agent_tools;
pub mod context;
pub mod error;
pub mod normalize;
pub mod pin_widget;
pub mod routines;
pub mod shaper;
pub mod smart_form;
pub mod theme_normalize;

pub use agent_tools::{
    agent_tool_schemas, agent_tool_schemas_json, dispatch_agent_tool, format_memory_key_slug,
    get_ir_guide_slice, lookup_tool_meta, normalize_set_theme_args, render_compact_tools_menu,
    undo_agent_action, AgentMarkdownConflictPolicy, AgentPendingItem, AgentToolContext,
    AgentToolMeta, AgentToolOutput, AgentToolProfile, AgentToolSideEffect, AgentToolState,
    AgentUndoEntry, AGENT_LOOP_PROMPT_TOKEN_LIMIT, AGENT_LOOP_SYSTEM_PROMPT,
    AGENT_TOOLS_SCHEMA_TOKEN_LIMIT, AGENT_TOOL_CATALOG, CORE_COMPACT_MENU_TOKEN_LIMIT,
    CORE_TOOLS_SCHEMA_TOKEN_LIMIT, FULL_COMPACT_MENU_TOKEN_LIMIT,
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
