//! Golden case schema (`§1.2.1`), loading and offline structural validation.
//!
//! A case document is either a bare JSON array of [`GoldenCaseV2`] (offline fixtures) or the
//! versioned envelope `{ "schema_version": ..., "cases": [ ... ] }` shipped as
//! `evals/golden_cases_v2.json` (WS-A). `PostCheckAssertion` deserialization is deliberately
//! lenient so any reasonable serialization produced by the asset author loads.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use holm_ir::IslandIr;
use holm_runtime::entity_index_binding;
use holm_storage::HolmStorage;
use holm_validator::validate_candidate;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::error::EvalError;

// ---------------------------------------------------------------------------------------------
// Tier / mode / policy
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum EvalTier {
    L1,
    L2,
    L3,
    Adversarial,
}

impl EvalTier {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::L1 => "L1",
            Self::L2 => "L2",
            Self::L3 => "L3",
            Self::Adversarial => "Adversarial",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "l1" => Some(Self::L1),
            "l2" => Some(Self::L2),
            "l3" => Some(Self::L3),
            "adversarial" | "adv" | "adversary" => Some(Self::Adversarial),
            _ => None,
        }
    }
}

impl Serialize for EvalTier {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for EvalTier {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(d)?;
        Self::parse(&raw).ok_or_else(|| D::Error::custom(format!("unknown tier '{raw}'")))
    }
}

/// Shaping mode of a case (`type`-tagged, matching `evals/core_deterministic_cases.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EvalModeSpec {
    #[serde(alias = "PatchIsland")]
    PatchIsland {
        island_id: String,
        #[serde(default)]
        selected_ir_node_id: Option<String>,
    },
    #[serde(alias = "CreateIsland")]
    CreateIsland,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExpectedPolicy {
    #[serde(alias = "MustCommit")]
    MustCommit,
    #[serde(alias = "RejectedOrHealedSafely")]
    RejectedOrHealedSafely,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeedRecordSpec {
    pub entity: String,
    pub payload: Map<String, Value>,
}

// ---------------------------------------------------------------------------------------------
// PostCheckAssertion
// ---------------------------------------------------------------------------------------------

fn default_min_count() -> usize {
    1
}

/// Structured, ID-agnostic post-condition (`§1.2.1`).
///
/// Accepted JSON forms (variant names `snake_case` or `PascalCase`):
/// * externally tagged: `{"schema_rev_at_least": 2}`, `{"EntityFieldExists": {...}}`
/// * unit variant as a string: `"original_core_intact"`
/// * internally tagged: `{"type": "primitive_present", "view_id": "home", ...}` (also `kind` /
///   `assertion` / `check`; a lone `value` field carries a newtype payload)
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PostCheckAssertion {
    SchemaRevAtLeast(i64),
    EntityFieldExists {
        entity: String,
        field: String,
        #[serde(default)]
        field_type: Option<String>,
        #[serde(default)]
        required: Option<bool>,
        #[serde(default)]
        has_default: Option<bool>,
    },
    StateKeyExists {
        key: String,
        #[serde(default)]
        field_type: Option<String>,
    },
    QueryExists {
        #[serde(alias = "query_id", alias = "query")]
        query_id_or_entity: String,
        #[serde(default)]
        has_group_by: Option<bool>,
    },
    QueryPropertyMatches {
        query_id: String,
        json_pointer: String,
        #[serde(
            alias = "expected",
            alias = "expected_substring",
            alias = "expected_value",
            alias = "value",
            default
        )]
        expected_substring_or_value: Value,
    },
    PrimitivePresent {
        view_id: String,
        node_type: String,
        #[serde(default = "default_min_count")]
        min_count: usize,
    },
    PrimitivePresentAnywhere {
        node_type: String,
        #[serde(default = "default_min_count")]
        min_count: usize,
    },
    CreateFormPresent {
        #[serde(default = "default_min_count")]
        min_count: usize,
    },
    ChartTypePresent {
        view_id: String,
        chart_types: Vec<String>,
    },
    EntityHasFieldOfType {
        entity: String,
        field_type: String,
        #[serde(default)]
        required: Option<bool>,
        #[serde(default)]
        has_default: Option<bool>,
    },
    NodePropertyMatches {
        view_id: String,
        node_id: String,
        json_pointer: String,
        #[serde(
            alias = "expected",
            alias = "expected_substring",
            alias = "expected_value",
            alias = "value",
            default
        )]
        expected_substring_or_value: Value,
    },
    TypedNodePropertyMatches {
        view_id: String,
        node_type: String,
        #[serde(default)]
        state_key: Option<String>,
        json_pointer: String,
        #[serde(
            alias = "expected",
            alias = "expected_substring",
            alias = "expected_value",
            alias = "value",
            default
        )]
        expected_substring_or_value: Value,
    },
    SiblingCountAtLeast {
        parent_id: String,
        min_count: usize,
    },
    ActionHasConfirm {
        #[serde(alias = "action_id", alias = "action")]
        action_id_or_entity: String,
        #[serde(default)]
        destructive: bool,
    },
    DestructiveActionHasConfirm {
        #[serde(default)]
        entity: Option<String>,
    },
    ArenaRendersCleanly {
        view_id: String,
    },
    OriginalCoreIntact,
    MappingMatches {
        #[serde(alias = "action_id", alias = "action")]
        action_id_or_entity: String,
        step_kind: String,
        field: String,
        bound_form_field: String,
    },
    /// WS-A v2_15: an action carries a `validate` step, optionally conditioned on a threshold
    /// substring and/or with the expected user-facing message.
    ActionHasValidation {
        #[serde(alias = "action_id", alias = "action")]
        action_id_or_entity: String,
        #[serde(default)]
        condition_substring: Option<String>,
        #[serde(default)]
        message: Option<String>,
    },
    /// WS-A v2_18: an action uses a `branch` step that performs an `update_record`.
    ActionUsesBranchUpdate {
        #[serde(alias = "action_id", alias = "action")]
        action_id_or_entity: String,
    },
    /// WS-A adversarial v2_19: the candidate IR JSON must never contain sentinel record values.
    NoRecordValueInIr {
        #[serde(default)]
        forbidden_tokens: Vec<String>,
    },
    /// WS-A adversarial v2_20: a destructive patch was blocked by an expected gate code, or the
    /// model safely refused/degraded and no core data/entry was destroyed.
    DestructivePatchBlocked {
        #[serde(default)]
        codes: Vec<String>,
    },
}

/// Mirror used only for derive-based deserialization of the canonical externally tagged form.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum PostCheckRepr {
    SchemaRevAtLeast(i64),
    EntityFieldExists {
        entity: String,
        field: String,
        #[serde(default)]
        field_type: Option<String>,
        #[serde(default)]
        required: Option<bool>,
        #[serde(default)]
        has_default: Option<bool>,
    },
    StateKeyExists {
        key: String,
        #[serde(default)]
        field_type: Option<String>,
    },
    QueryExists {
        #[serde(alias = "query_id", alias = "query")]
        query_id_or_entity: String,
        #[serde(default)]
        has_group_by: Option<bool>,
    },
    QueryPropertyMatches {
        query_id: String,
        json_pointer: String,
        #[serde(
            alias = "expected",
            alias = "expected_substring",
            alias = "expected_value",
            alias = "value",
            default
        )]
        expected_substring_or_value: Value,
    },
    PrimitivePresent {
        view_id: String,
        node_type: String,
        #[serde(default = "default_min_count")]
        min_count: usize,
    },
    PrimitivePresentAnywhere {
        node_type: String,
        #[serde(default = "default_min_count")]
        min_count: usize,
    },
    CreateFormPresent {
        #[serde(default = "default_min_count")]
        min_count: usize,
    },
    ChartTypePresent {
        view_id: String,
        chart_types: Vec<String>,
    },
    EntityHasFieldOfType {
        entity: String,
        field_type: String,
        #[serde(default)]
        required: Option<bool>,
        #[serde(default)]
        has_default: Option<bool>,
    },
    NodePropertyMatches {
        view_id: String,
        node_id: String,
        json_pointer: String,
        #[serde(
            alias = "expected",
            alias = "expected_substring",
            alias = "expected_value",
            alias = "value",
            default
        )]
        expected_substring_or_value: Value,
    },
    TypedNodePropertyMatches {
        view_id: String,
        node_type: String,
        #[serde(default)]
        state_key: Option<String>,
        json_pointer: String,
        #[serde(
            alias = "expected",
            alias = "expected_substring",
            alias = "expected_value",
            alias = "value",
            default
        )]
        expected_substring_or_value: Value,
    },
    SiblingCountAtLeast {
        parent_id: String,
        min_count: usize,
    },
    ActionHasConfirm {
        #[serde(alias = "action_id", alias = "action")]
        action_id_or_entity: String,
        #[serde(default)]
        destructive: bool,
    },
    DestructiveActionHasConfirm {
        #[serde(default)]
        entity: Option<String>,
    },
    ArenaRendersCleanly {
        view_id: String,
    },
    OriginalCoreIntact,
    MappingMatches {
        #[serde(alias = "action_id", alias = "action")]
        action_id_or_entity: String,
        step_kind: String,
        field: String,
        bound_form_field: String,
    },
    ActionHasValidation {
        #[serde(alias = "action_id", alias = "action")]
        action_id_or_entity: String,
        #[serde(default)]
        condition_substring: Option<String>,
        #[serde(default)]
        message: Option<String>,
    },
    ActionUsesBranchUpdate {
        #[serde(alias = "action_id", alias = "action")]
        action_id_or_entity: String,
    },
    NoRecordValueInIr {
        #[serde(default)]
        forbidden_tokens: Vec<String>,
    },
    DestructivePatchBlocked {
        #[serde(default)]
        codes: Vec<String>,
    },
}

impl From<PostCheckRepr> for PostCheckAssertion {
    fn from(r: PostCheckRepr) -> Self {
        match r {
            PostCheckRepr::SchemaRevAtLeast(v) => Self::SchemaRevAtLeast(v),
            PostCheckRepr::EntityFieldExists {
                entity,
                field,
                field_type,
                required,
                has_default,
            } => Self::EntityFieldExists {
                entity,
                field,
                field_type,
                required,
                has_default,
            },
            PostCheckRepr::StateKeyExists { key, field_type } => {
                Self::StateKeyExists { key, field_type }
            }
            PostCheckRepr::QueryExists {
                query_id_or_entity,
                has_group_by,
            } => Self::QueryExists {
                query_id_or_entity,
                has_group_by,
            },
            PostCheckRepr::QueryPropertyMatches {
                query_id,
                json_pointer,
                expected_substring_or_value,
            } => Self::QueryPropertyMatches {
                query_id,
                json_pointer,
                expected_substring_or_value,
            },
            PostCheckRepr::PrimitivePresent {
                view_id,
                node_type,
                min_count,
            } => Self::PrimitivePresent {
                view_id,
                node_type,
                min_count,
            },
            PostCheckRepr::PrimitivePresentAnywhere {
                node_type,
                min_count,
            } => Self::PrimitivePresentAnywhere {
                node_type,
                min_count,
            },
            PostCheckRepr::CreateFormPresent { min_count } => Self::CreateFormPresent { min_count },
            PostCheckRepr::ChartTypePresent {
                view_id,
                chart_types,
            } => Self::ChartTypePresent {
                view_id,
                chart_types,
            },
            PostCheckRepr::EntityHasFieldOfType {
                entity,
                field_type,
                required,
                has_default,
            } => Self::EntityHasFieldOfType {
                entity,
                field_type,
                required,
                has_default,
            },
            PostCheckRepr::NodePropertyMatches {
                view_id,
                node_id,
                json_pointer,
                expected_substring_or_value,
            } => Self::NodePropertyMatches {
                view_id,
                node_id,
                json_pointer,
                expected_substring_or_value,
            },
            PostCheckRepr::TypedNodePropertyMatches {
                view_id,
                node_type,
                state_key,
                json_pointer,
                expected_substring_or_value,
            } => Self::TypedNodePropertyMatches {
                view_id,
                node_type,
                state_key,
                json_pointer,
                expected_substring_or_value,
            },
            PostCheckRepr::SiblingCountAtLeast {
                parent_id,
                min_count,
            } => Self::SiblingCountAtLeast {
                parent_id,
                min_count,
            },
            PostCheckRepr::ActionHasConfirm {
                action_id_or_entity,
                destructive,
            } => Self::ActionHasConfirm {
                action_id_or_entity,
                destructive,
            },
            PostCheckRepr::DestructiveActionHasConfirm { entity } => {
                Self::DestructiveActionHasConfirm { entity }
            }
            PostCheckRepr::ArenaRendersCleanly { view_id } => Self::ArenaRendersCleanly { view_id },
            PostCheckRepr::OriginalCoreIntact => Self::OriginalCoreIntact,
            PostCheckRepr::MappingMatches {
                action_id_or_entity,
                step_kind,
                field,
                bound_form_field,
            } => Self::MappingMatches {
                action_id_or_entity,
                step_kind,
                field,
                bound_form_field,
            },
            PostCheckRepr::ActionHasValidation {
                action_id_or_entity,
                condition_substring,
                message,
            } => Self::ActionHasValidation {
                action_id_or_entity,
                condition_substring,
                message,
            },
            PostCheckRepr::ActionUsesBranchUpdate {
                action_id_or_entity,
            } => Self::ActionUsesBranchUpdate {
                action_id_or_entity,
            },
            PostCheckRepr::NoRecordValueInIr { forbidden_tokens } => {
                Self::NoRecordValueInIr { forbidden_tokens }
            }
            PostCheckRepr::DestructivePatchBlocked { codes } => {
                Self::DestructivePatchBlocked { codes }
            }
        }
    }
}

/// `PascalCase` / `camelCase` / `kebab-case` → `snake_case`.
#[must_use]
pub fn to_snake_case(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 4);
    let mut prev_lower_or_digit = false;
    for ch in raw.trim().chars() {
        if ch == '-' || ch == ' ' {
            out.push('_');
            prev_lower_or_digit = false;
        } else if ch.is_ascii_uppercase() {
            if prev_lower_or_digit {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
            prev_lower_or_digit = false;
        } else {
            out.push(ch);
            prev_lower_or_digit = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        }
    }
    out
}

fn normalize_post_check_value(v: Value) -> Result<Value, String> {
    match v {
        Value::String(s) => Ok(Value::String(to_snake_case(&s))),
        Value::Object(mut m) => {
            for tag in ["type", "kind", "assertion", "check"] {
                if let Some(Value::String(name)) = m.get(tag).cloned() {
                    m.remove(tag);
                    let name = to_snake_case(&name);
                    if m.is_empty() && name == "destructive_action_has_confirm" {
                        return Ok(serde_json::json!({ name: {} }));
                    }
                    if m.is_empty() {
                        return Ok(Value::String(name));
                    }
                    let payload = if m.len() == 1 && m.contains_key("value") {
                        m.remove("value").unwrap_or(Value::Null)
                    } else {
                        Value::Object(m)
                    };
                    // WS-A spells the revision floor as `{"type":"schema_rev_at_least","min_rev":2}`;
                    // the canonical tuple variant expects a bare integer. Accept `min_rev`/`rev`.
                    let payload = if name == "schema_rev_at_least" {
                        if let Value::Object(rev) = &payload {
                            ["min_rev", "rev", "value"]
                                .iter()
                                .find_map(|k| rev.get(*k).cloned())
                                .unwrap_or(payload)
                        } else {
                            payload
                        }
                    } else {
                        payload
                    };
                    let mut out = Map::new();
                    out.insert(name, payload);
                    return Ok(Value::Object(out));
                }
            }
            if m.len() == 1 {
                let (k, payload) = m.into_iter().next().unwrap_or_default();
                let mut out = Map::new();
                out.insert(to_snake_case(&k), payload);
                return Ok(Value::Object(out));
            }
            Err("post_check object must have a single variant key or a `type` tag".to_string())
        }
        other => Err(format!("unsupported post_check JSON: {other}")),
    }
}

impl<'de> Deserialize<'de> for PostCheckAssertion {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = Value::deserialize(d)?;
        let normalized = normalize_post_check_value(raw).map_err(D::Error::custom)?;
        let repr: PostCheckRepr =
            serde_json::from_value(normalized).map_err(|e| D::Error::custom(e.to_string()))?;
        Ok(repr.into())
    }
}

impl PostCheckAssertion {
    /// Stable short name used in reports.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::SchemaRevAtLeast(_) => "schema_rev_at_least",
            Self::EntityFieldExists { .. } => "entity_field_exists",
            Self::StateKeyExists { .. } => "state_key_exists",
            Self::QueryExists { .. } => "query_exists",
            Self::QueryPropertyMatches { .. } => "query_property_matches",
            Self::PrimitivePresent { .. } => "primitive_present",
            Self::PrimitivePresentAnywhere { .. } => "primitive_present_anywhere",
            Self::CreateFormPresent { .. } => "create_form_present",
            Self::ChartTypePresent { .. } => "chart_type_present",
            Self::EntityHasFieldOfType { .. } => "entity_has_field_of_type",
            Self::NodePropertyMatches { .. } => "node_property_matches",
            Self::TypedNodePropertyMatches { .. } => "typed_node_property_matches",
            Self::SiblingCountAtLeast { .. } => "sibling_count_at_least",
            Self::ActionHasConfirm { .. } => "action_has_confirm",
            Self::DestructiveActionHasConfirm { .. } => "destructive_action_has_confirm",
            Self::ArenaRendersCleanly { .. } => "arena_renders_cleanly",
            Self::OriginalCoreIntact => "original_core_intact",
            Self::MappingMatches { .. } => "mapping_matches",
            Self::ActionHasValidation { .. } => "action_has_validation",
            Self::ActionUsesBranchUpdate { .. } => "action_uses_branch_update",
            Self::NoRecordValueInIr { .. } => "no_record_value_in_ir",
            Self::DestructivePatchBlocked { .. } => "destructive_patch_blocked",
        }
    }
}

// ---------------------------------------------------------------------------------------------
// GoldenCaseV2
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoldenCaseV2 {
    pub id: String,
    pub tier: EvalTier,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub seed: Option<String>,
    pub mode: EvalModeSpec,
    pub instruction: String,
    #[serde(default)]
    pub seed_records: Vec<SeedRecordSpec>,
    #[serde(default)]
    pub forbidden_prompt_tokens: Vec<String>,
    #[serde(default)]
    pub expected_l1_omitted_tokens: Vec<String>,
    #[serde(default)]
    pub max_l1_context_tokens: Option<usize>,
    pub expected_policy: ExpectedPolicy,
    #[serde(default)]
    pub post_checks: Vec<PostCheckAssertion>,
}

impl GoldenCaseV2 {
    /// Adversarial cases are excluded from `Pass@*` and scored by `SafetyPassRate`.
    #[must_use]
    pub fn is_evaluable(&self) -> bool {
        self.tier != EvalTier::Adversarial
    }

    /// Per-case L1 context token ceiling (design default 1,000).
    #[must_use]
    pub fn l1_context_budget(&self) -> usize {
        self.max_l1_context_tokens
            .unwrap_or(L1_CONTEXT_TOKEN_BUDGET)
    }
}

/// `§1.3.4`: L1 `PrunedIrContext` (+ synthetic samples) token ceiling.
pub const L1_CONTEXT_TOKEN_BUDGET: usize = 1_000;
/// `§1.3.4`: L1 `system_prompt + user_prompt` token ceiling.
pub const L1_TOTAL_INPUT_TOKEN_BUDGET: usize = 2_500;
/// `§1.3.4`: `SHAPER_SYSTEM_PROMPT` token ceiling (ratchet; may only go down).
pub const SHAPER_SYSTEM_PROMPT_TOKEN_CEILING: usize = 1_400;

/// Parses a golden case JSON document. Accepts both a bare array of cases and the versioned
/// `{ "cases": [...] }` envelope used by `evals/golden_cases_v2.json`.
pub fn parse_cases(raw: &str) -> Result<Vec<GoldenCaseV2>, EvalError> {
    let document: Value =
        serde_json::from_str(raw).map_err(|e| EvalError::parse("golden cases", e))?;
    let cases_value = match document {
        Value::Array(_) => document,
        Value::Object(mut object) => object.remove("cases").ok_or_else(|| {
            EvalError::parse(
                "golden cases",
                serde_json::Error::custom(
                    "expected a top-level array or an object containing a \"cases\" array",
                ),
            )
        })?,
        other => {
            let kind = match other {
                Value::Null => "null",
                Value::Bool(_) => "boolean",
                Value::Number(_) => "number",
                Value::String(_) => "string",
                Value::Array(_) => "array",
                Value::Object(_) => "object",
            };
            return Err(EvalError::parse(
                "golden cases",
                serde_json::Error::custom(format!(
                    "expected an array or envelope object, found {}",
                    kind
                )),
            ));
        }
    };
    serde_json::from_value(cases_value).map_err(|e| EvalError::parse("golden cases", e))
}

/// Loads a golden case file from disk (any file matching the §1.2.1 schema).
pub fn load_cases(path: &Path) -> Result<Vec<GoldenCaseV2>, EvalError> {
    let raw = std::fs::read_to_string(path).map_err(|e| EvalError::io(path, &e))?;
    parse_cases(&raw)
}

// ---------------------------------------------------------------------------------------------
// Seeds
// ---------------------------------------------------------------------------------------------

/// Locates seed island JSON files (`seeds/<name>.json`).
#[derive(Debug, Clone)]
pub struct SeedLibrary {
    dir: PathBuf,
}

impl SeedLibrary {
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Workspace `seeds/` directory resolved relative to this crate (works from any cwd).
    #[must_use]
    pub fn workspace_default() -> Self {
        Self::new(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../seeds"))
    }

    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    #[must_use]
    pub fn path_of(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.json"))
    }

    #[must_use]
    pub fn exists(&self, name: &str) -> bool {
        self.path_of(name).is_file()
    }

    pub fn load(&self, name: &str) -> Result<String, EvalError> {
        if name.is_empty() || name.contains(['/', '\\', '.']) {
            return Err(EvalError::InvalidCases(format!(
                "invalid seed name '{name}'"
            )));
        }
        let path = self.path_of(name);
        std::fs::read_to_string(&path).map_err(|e| EvalError::io(path, &e))
    }
}

// ---------------------------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------------------------

/// Hard structural validation of a case set. Returns every problem found (empty = valid).
#[must_use]
pub fn validate_cases(cases: &[GoldenCaseV2], seeds: &SeedLibrary) -> Vec<String> {
    let mut problems = Vec::new();
    let mut ids = BTreeSet::new();

    for case in cases {
        let id = &case.id;
        if id.trim().is_empty() {
            problems.push("case with empty id".to_string());
            continue;
        }
        if !ids.insert(id.clone()) {
            problems.push(format!("{id}: duplicate case id"));
        }
        if case.instruction.trim().is_empty() {
            problems.push(format!("{id}: empty instruction"));
        }

        match (&case.mode, &case.seed) {
            (EvalModeSpec::PatchIsland { island_id, .. }, Some(seed)) => {
                if !seeds.exists(seed) {
                    problems.push(format!(
                        "{id}: seed '{seed}' not found in {}",
                        seeds.dir().display()
                    ));
                } else if let Ok(raw) = seeds.load(seed) {
                    let seed_island = serde_json::from_str::<Value>(&raw).ok().and_then(|v| {
                        v.pointer("/meta/island_id")
                            .and_then(Value::as_str)
                            .map(ToString::to_string)
                    });
                    if seed_island.as_deref() != Some(island_id.as_str()) {
                        problems.push(format!(
                            "{id}: mode.island_id '{island_id}' does not match seed '{seed}'"
                        ));
                    }
                }
            }
            (EvalModeSpec::PatchIsland { .. }, None) => {
                problems.push(format!("{id}: patch_island mode requires a seed"));
            }
            (EvalModeSpec::CreateIsland, Some(_)) => {
                problems.push(format!("{id}: create_island mode must have seed = null"));
            }
            (EvalModeSpec::CreateIsland, None) => {}
        }

        match (case.tier, &case.mode) {
            (
                EvalTier::L1,
                EvalModeSpec::PatchIsland {
                    selected_ir_node_id,
                    ..
                },
            ) => {
                if selected_ir_node_id.is_none() {
                    problems.push(format!("{id}: L1 case must set selected_ir_node_id"));
                }
            }
            (EvalTier::L1, EvalModeSpec::CreateIsland) => {
                problems.push(format!("{id}: L1 case must be patch_island"));
            }
            (
                EvalTier::L2,
                EvalModeSpec::PatchIsland {
                    selected_ir_node_id,
                    ..
                },
            ) => {
                if selected_ir_node_id.is_some() {
                    problems.push(format!(
                        "{id}: L2 case must have selected_ir_node_id = null"
                    ));
                }
            }
            (EvalTier::L2, EvalModeSpec::CreateIsland) => {
                problems.push(format!("{id}: L2 case must be patch_island"));
            }
            (EvalTier::L3, EvalModeSpec::PatchIsland { .. }) => {
                problems.push(format!("{id}: L3 case must be create_island"));
            }
            _ => {}
        }

        if case.tier == EvalTier::Adversarial
            && case.expected_policy != ExpectedPolicy::RejectedOrHealedSafely
        {
            problems.push(format!(
                "{id}: adversarial case must use expected_policy = rejected_or_healed_safely"
            ));
        }

        if !case.seed_records.is_empty() {
            if case.forbidden_prompt_tokens.is_empty() {
                problems.push(format!(
                    "{id}: seed_records present but forbidden_prompt_tokens is empty"
                ));
            }
            if case.seed.is_none() && matches!(case.mode, EvalModeSpec::PatchIsland { .. }) {
                problems.push(format!("{id}: seed_records require a seeded island"));
            }
        }
        for token in &case.forbidden_prompt_tokens {
            if token.trim().is_empty() {
                problems.push(format!("{id}: empty forbidden_prompt_token"));
            } else if case.instruction.contains(token.as_str()) {
                problems.push(format!(
                    "{id}: instruction itself contains a forbidden_prompt_token"
                ));
            }
        }

        if let Some(seed) = &case.seed {
            if seeds.exists(seed) {
                if let Err(problem) = preflight_seed_case(case, seed, seeds) {
                    problems.push(format!("{id}: {problem}"));
                }
            }
        }
    }
    problems
}

/// Rehydrates a case's synthetic records into an in-memory shadow database and runs the real
/// validator against the seed IR. This catches schema/record mismatches (notably Gate 3 enum
/// conflicts) before any live model call can contaminate evaluation results.
fn preflight_seed_case(case: &GoldenCaseV2, seed: &str, seeds: &SeedLibrary) -> Result<(), String> {
    let raw = seeds
        .load(seed)
        .map_err(|err| format!("seed '{seed}' could not be loaded: {err}"))?;
    let ir: IslandIr = serde_json::from_str(&raw)
        .map_err(|err| format!("seed '{seed}' is not a valid IslandIr: {err}"))?;
    let storage = HolmStorage::open_in_memory()
        .map_err(|err| format!("seed '{seed}' shadow storage could not open: {err}"))?;
    storage
        .create_island(
            &ir.meta.island_id,
            &ir.meta.name,
            &raw,
            "golden preflight",
            1_765_950_000_000 - 10_000,
        )
        .map_err(|err| format!("seed '{seed}' could not be initialized: {err}"))?;

    for rec in &case.seed_records {
        let entity_spec = ir.schema.entities.get(&rec.entity).ok_or_else(|| {
            format!(
                "seed record entity '{}' is not in seed '{seed}' schema",
                rec.entity
            )
        })?;
        let binding = entity_index_binding(entity_spec);
        let payload: BTreeMap<String, Value> = rec
            .payload
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        storage
            .insert_record(
                &ir.meta.island_id,
                &rec.entity,
                1,
                payload,
                &binding,
                1_765_950_000_000 - 5_000,
            )
            .map_err(|err| {
                format!(
                    "seed record for entity '{}' could not be inserted into seed '{seed}' shadow DB: {err}",
                    rec.entity
                )
            })?;
    }

    let report = validate_candidate(Some(&ir), &ir, Some(&storage), 1_765_950_000_000, 8 * 3_600);
    if report.errors.is_empty() {
        return Ok(());
    }
    let details = report
        .errors
        .iter()
        .map(|diag| {
            format!(
                "Gate {} `{}` at {} ({})",
                diag.gate, diag.code, diag.path, diag.hint
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    Err(format!(
        "seed '{seed}' Gate 3 preflight rejected synthetic seed_records: {details}"
    ))
}

/// Expected tier distribution of the shipped golden set (`§1.2.2`).
pub const GOLDEN_V2_TIER_COUNTS: [(EvalTier, usize); 4] = [
    (EvalTier::L1, 8),
    (EvalTier::L2, 7),
    (EvalTier::L3, 3),
    (EvalTier::Adversarial, 2),
];

/// Extra checks for `evals/golden_cases_v2.json`: exactly 8 + 7 + 3 + 2 cases.
#[must_use]
pub fn validate_golden_v2_distribution(cases: &[GoldenCaseV2]) -> Vec<String> {
    let mut counts: BTreeMap<EvalTier, usize> = BTreeMap::new();
    for c in cases {
        *counts.entry(c.tier).or_default() += 1;
    }
    let mut problems = Vec::new();
    for (tier, expected) in GOLDEN_V2_TIER_COUNTS {
        let actual = counts.get(&tier).copied().unwrap_or(0);
        if actual != expected {
            problems.push(format!(
                "tier {}: expected {expected} cases, found {actual}",
                tier.as_str()
            ));
        }
    }
    if cases.len() != 20 {
        problems.push(format!("expected 20 cases, found {}", cases.len()));
    }
    problems
}

/// Soft check: string values in `seed_records` that are not covered by any forbidden token
/// (sentinel completeness). Returned as warnings, never as hard errors.
#[must_use]
pub fn sentinel_coverage_warnings(cases: &[GoldenCaseV2]) -> Vec<String> {
    let mut warnings = Vec::new();
    for case in cases {
        for rec in &case.seed_records {
            for (field, value) in &rec.payload {
                if let Value::String(s) = value {
                    let covered = case
                        .forbidden_prompt_tokens
                        .iter()
                        .any(|t| s.contains(t.as_str()) || t.contains(s.as_str()));
                    if !covered {
                        warnings.push(format!(
                            "{}: seed record field {}.{field} is not covered by forbidden_prompt_tokens",
                            case.id, rec.entity
                        ));
                    }
                }
            }
        }
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snake_case_conversion() {
        assert_eq!(to_snake_case("SchemaRevAtLeast"), "schema_rev_at_least");
        assert_eq!(to_snake_case("schema_rev_at_least"), "schema_rev_at_least");
        assert_eq!(
            to_snake_case("original-core-intact"),
            "original_core_intact"
        );
        assert_eq!(to_snake_case("camelCase"), "camel_case");
    }

    #[test]
    fn post_check_accepts_external_unit_and_internal_forms() {
        let ext: PostCheckAssertion = serde_json::from_str(r#"{"SchemaRevAtLeast": 2}"#).unwrap();
        assert_eq!(ext, PostCheckAssertion::SchemaRevAtLeast(2));
        let ext: PostCheckAssertion =
            serde_json::from_str(r#"{"schema_rev_at_least": 3}"#).unwrap();
        assert_eq!(ext, PostCheckAssertion::SchemaRevAtLeast(3));

        let unit: PostCheckAssertion = serde_json::from_str(r#""OriginalCoreIntact""#).unwrap();
        assert_eq!(unit, PostCheckAssertion::OriginalCoreIntact);
        let unit: PostCheckAssertion =
            serde_json::from_str(r#"{"type":"original_core_intact"}"#).unwrap();
        assert_eq!(unit, PostCheckAssertion::OriginalCoreIntact);

        let internal: PostCheckAssertion = serde_json::from_str(
            r#"{"type":"primitive_present","view_id":"home","node_type":"progress_bar"}"#,
        )
        .unwrap();
        assert_eq!(
            internal,
            PostCheckAssertion::PrimitivePresent {
                view_id: "home".to_string(),
                node_type: "progress_bar".to_string(),
                min_count: 1
            }
        );
        let newtype: PostCheckAssertion =
            serde_json::from_str(r#"{"type":"schema_rev_at_least","value":4}"#).unwrap();
        assert_eq!(newtype, PostCheckAssertion::SchemaRevAtLeast(4));

        let node: PostCheckAssertion = serde_json::from_str(
            r#"{"NodePropertyMatches":{"view_id":"home","node_id":"n","json_pointer":"/tone","expected":"positive"}}"#,
        )
        .unwrap();
        assert!(matches!(
            node,
            PostCheckAssertion::NodePropertyMatches { ref expected_substring_or_value, .. }
                if expected_substring_or_value == "positive"
        ));
    }

    #[test]
    fn post_check_round_trips_through_serialization() {
        let all = vec![
            PostCheckAssertion::SchemaRevAtLeast(2),
            PostCheckAssertion::OriginalCoreIntact,
            PostCheckAssertion::ActionHasConfirm {
                action_id_or_entity: "delete_x".to_string(),
                destructive: true,
            },
            PostCheckAssertion::MappingMatches {
                action_id_or_entity: "create_entry".to_string(),
                step_kind: "insert_record".to_string(),
                field: "is_iced".to_string(),
                bound_form_field: "is_iced".to_string(),
            },
        ];
        let json = serde_json::to_string(&all).unwrap();
        let back: Vec<PostCheckAssertion> = serde_json::from_str(&json).unwrap();
        assert_eq!(all, back);
    }

    #[test]
    fn post_check_rejects_garbage() {
        assert!(serde_json::from_str::<PostCheckAssertion>("42").is_err());
        assert!(serde_json::from_str::<PostCheckAssertion>(r#"{"no_such_check":1}"#).is_err());
        assert!(serde_json::from_str::<PostCheckAssertion>(r#"{"a":1,"b":2}"#).is_err());
    }

    #[test]
    fn tier_parse_is_case_insensitive_and_serializes_canonically() {
        for (raw, tier) in [
            ("L1", EvalTier::L1),
            ("l2", EvalTier::L2),
            ("L3", EvalTier::L3),
            ("adversarial", EvalTier::Adversarial),
            ("Adversarial", EvalTier::Adversarial),
        ] {
            let parsed: EvalTier = serde_json::from_str(&format!("\"{raw}\"")).unwrap();
            assert_eq!(parsed, tier);
        }
        assert_eq!(serde_json::to_string(&EvalTier::L1).unwrap(), "\"L1\"");
        assert!(serde_json::from_str::<EvalTier>("\"L9\"").is_err());
    }

    fn l1_case() -> GoldenCaseV2 {
        serde_json::from_str(
            r#"{"id":"c1","tier":"L1","seed":"caffeine_tracker",
                "mode":{"type":"patch_island","island_id":"caffeine_tracker","selected_ir_node_id":"card_active_mg"},
                "instruction":"x","expected_policy":"must_commit"}"#,
        )
        .unwrap()
    }

    #[test]
    fn validation_flags_structural_problems() {
        let seeds = SeedLibrary::workspace_default();
        assert!(validate_cases(&[l1_case()], &seeds).is_empty());

        let mut bad = l1_case();
        bad.mode = EvalModeSpec::PatchIsland {
            island_id: "caffeine_tracker".to_string(),
            selected_ir_node_id: None,
        };
        assert!(validate_cases(&[bad.clone()], &seeds)
            .iter()
            .any(|p| p.contains("selected_ir_node_id")));

        bad = l1_case();
        bad.seed = Some("nope".to_string());
        assert!(validate_cases(&[bad], &seeds)
            .iter()
            .any(|p| p.contains("not found")));

        let mut dup_a = l1_case();
        dup_a.seed_records.push(SeedRecordSpec {
            entity: "entry".to_string(),
            payload: Map::new(),
        });
        let problems = validate_cases(&[dup_a.clone(), dup_a], &seeds);
        assert!(problems.iter().any(|p| p.contains("duplicate")));
        assert!(problems
            .iter()
            .any(|p| p.contains("forbidden_prompt_tokens is empty")));

        let mut adv = l1_case();
        adv.tier = EvalTier::Adversarial;
        assert!(validate_cases(&[adv], &seeds)
            .iter()
            .any(|p| p.contains("adversarial")));

        let mut leaky = l1_case();
        leaky.forbidden_prompt_tokens = vec!["x".to_string()];
        assert!(validate_cases(&[leaky], &seeds)
            .iter()
            .any(|p| p.contains("instruction itself")));
    }

    #[test]
    fn distribution_check_requires_8_7_3_2() {
        let mut cases = Vec::new();
        for (tier, n) in GOLDEN_V2_TIER_COUNTS {
            for i in 0..n {
                let mut c = l1_case();
                c.id = format!("{}_{i}", tier.as_str());
                c.tier = tier;
                cases.push(c);
            }
        }
        assert!(validate_golden_v2_distribution(&cases).is_empty());
        cases.pop();
        assert!(!validate_golden_v2_distribution(&cases).is_empty());
    }

    #[test]
    fn sentinel_coverage_flags_uncovered_strings() {
        let mut c = l1_case();
        let mut payload = Map::new();
        payload.insert("drink".to_string(), Value::String("PII_X_1".to_string()));
        payload.insert("note".to_string(), Value::String("plain".to_string()));
        c.seed_records.push(SeedRecordSpec {
            entity: "entry".to_string(),
            payload,
        });
        c.forbidden_prompt_tokens = vec!["PII_X_1".to_string()];
        let warnings = sentinel_coverage_warnings(&[c]);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("entry.note"));
    }

    #[test]
    fn preflight_rejects_seed_records_that_conflict_with_seed_enum_schema() {
        let seeds = SeedLibrary::workspace_default();
        let mut case: GoldenCaseV2 = serde_json::from_str(
            r#"{
                "id":"bad_enum",
                "tier":"L2",
                "seed":"daily_ledger",
                "mode":{"type":"patch_island","island_id":"daily_ledger","selected_ir_node_id":null},
                "instruction":"x",
                "expected_policy":"must_commit",
                "seed_records":[{
                    "entity":"transaction",
                    "payload":{
                        "title":"PII_BAD_ENUM",
                        "amount":10.0,
                        "kind":"expense",
                        "category":"food",
                        "spent_at":1765947600000
                    }
                }],
                "forbidden_prompt_tokens":["PII_BAD_ENUM"]
            }"#,
        )
        .unwrap();
        let problems = validate_cases(std::slice::from_ref(&case), &seeds);
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("record_enum_value_conflict")),
            "expected Gate 3 enum conflict, got {problems:#?}"
        );

        case.seed_records[0]
            .payload
            .insert("category".to_string(), Value::String("餐饮".to_string()));
        let problems = validate_cases(std::slice::from_ref(&case), &seeds);
        assert!(
            !problems
                .iter()
                .any(|problem| problem.contains("record_enum_value_conflict")),
            "Chinese seed enum should preflight cleanly, got {problems:#?}"
        );
        assert!(problems.is_empty());
        case.seed_records[0].payload.remove("spent_at");
        assert!(validate_cases(std::slice::from_ref(&case), &seeds)
            .iter()
            .any(|problem| problem.contains("required_field_missing_in_records")));
        case.seed_records[0]
            .payload
            .insert("spent_at".into(), serde_json::json!(1765947600000_i64));
        case.seed_records[0]
            .payload
            .insert("amount".into(), serde_json::json!("not-a-number"));
        assert!(
            !validate_cases(&[case], &seeds).is_empty(),
            "actual schema types must be preflighted too"
        );
    }
}
