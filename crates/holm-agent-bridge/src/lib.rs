//! Privacy-by-design Shaper context packing, local synthetic mock generation,
//! deterministic normalize / auto-repair layer, and inversion-of-control Step Loop state machine.

pub mod context;
pub mod error;
pub mod normalize;
pub mod shaper;
pub mod theme_normalize;

pub use context::{
    build_create_user_prompt, build_patch_user_prompt, estimate_tokens, generate_synthetic_samples,
    prune_ir_for_node, ActionBrief, AncestorStub, PackedIrContext, PromptPayload, PrunedIrContext,
    L3_CREATE_EXAMPLE_JSON, MAX_SYNTHETIC_SAMPLES, PATCH_EXAMPLE_JSON,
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
pub use shaper::{
    HealLevel, ShapeMode, ShapeRequest, ShapeStep, ShaperSessionStore, StepAttemptTrace,
    TracedShapeStep, MAX_SHAPE_ATTEMPTS,
};
