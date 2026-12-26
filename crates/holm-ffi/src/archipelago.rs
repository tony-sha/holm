//! UniFFI bindings for Holm v0.3.0 Archipelago (cross-island grants, schema briefs, and outcomes).
//!
//! Strictly flat records/enums, zero `serde_json::Value`, zero recursion, and zero network IO.
//! All `cross_island_grants` rows are device-local and never enter E2EE sync batches.

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use holm_ir::{ActionStep, IslandIr};
use holm_runtime::action::{
    CrossIslandActionCapability, CrossIslandNavigation, CrossIslandStepOutcome,
    CrossIslandStepStatus,
};
use holm_runtime::query::QueryDegradationStatus;
use holm_storage::{CrossIslandCapability, CrossIslandGrant};

use crate::types::{holm_btree_to_ffi_map, FfiFieldType, FfiHolmValue};
use crate::{HolmEngine, HolmFfiError};

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Capability granted from a source island to a target island (deny-by-default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiCrossIslandCapability {
    WriteRecord,
    DispatchAction,
}

impl From<FfiCrossIslandCapability> for CrossIslandCapability {
    fn from(v: FfiCrossIslandCapability) -> Self {
        match v {
            FfiCrossIslandCapability::WriteRecord => Self::WriteRecord,
            FfiCrossIslandCapability::DispatchAction => Self::DispatchAction,
        }
    }
}

impl From<CrossIslandCapability> for FfiCrossIslandCapability {
    fn from(v: CrossIslandCapability) -> Self {
        match v {
            CrossIslandCapability::WriteRecord => Self::WriteRecord,
            CrossIslandCapability::DispatchAction => Self::DispatchAction,
        }
    }
}

impl From<CrossIslandActionCapability> for FfiCrossIslandCapability {
    fn from(v: CrossIslandActionCapability) -> Self {
        match v {
            CrossIslandActionCapability::WriteRecord => Self::WriteRecord,
            CrossIslandActionCapability::DispatchAction => Self::DispatchAction,
        }
    }
}

/// Persisted local-only cross-island capability grant row.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiCrossIslandGrant {
    pub source_island_id: String,
    pub target_island_id: String,
    pub capability: FfiCrossIslandCapability,
    pub granted_at_ms: i64,
    pub revoked_at_ms: Option<i64>,
    pub is_active: bool,
    pub note: Option<String>,
}

impl From<CrossIslandGrant> for FfiCrossIslandGrant {
    fn from(v: CrossIslandGrant) -> Self {
        let is_active = v.revoked_at.is_none();
        Self {
            source_island_id: v.source_island_id,
            target_island_id: v.target_island_id,
            capability: v.capability.into(),
            granted_at_ms: v.granted_at,
            revoked_at_ms: v.revoked_at,
            is_active,
            note: v.note,
        }
    }
}

/// Kind of cross-island reference identified in an island's current head IR.
///
/// Read-only queries and `NavigateIsland` need no grant; the write variants map
/// to the local `write_record` / `dispatch_action` grant capabilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum FfiCrossIslandLinkKind {
    ReadQuery,
    Navigate,
    WriteRecord,
    DispatchAction,
}

impl FfiCrossIslandLinkKind {
    /// Fixed display/sort order required by the Item106 contract.
    fn order_rank(self) -> u8 {
        match self {
            Self::ReadQuery => 0,
            Self::Navigate => 1,
            Self::WriteRecord => 2,
            Self::DispatchAction => 3,
        }
    }
}

/// Privacy-safe structural cross-island link detected in one island's current head IR.
///
/// Only structural IDs are emitted: entity names, action IDs, and target island IDs.
/// No user record contents are ever read.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiCrossIslandLink {
    /// Island that declares the reference (the island whose head IR was summarized).
    pub source_island_id: String,
    /// Referenced target island.
    pub target_island_id: String,
    pub kind: FfiCrossIslandLinkKind,
    /// Deduped, sorted subjects: entities for read/write links, action IDs for
    /// dispatch links, empty for navigate links.
    pub target_subjects: Vec<String>,
    /// Total number of occurrences across queries and recursive action steps.
    pub reference_count: u32,
}

/// Compact field schema summary used by cross-island authorization and binding UIs.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiCrossIslandFieldSummary {
    pub name: String,
    pub field_type: FfiFieldType,
    pub required: bool,
    pub has_default: bool,
    pub enum_values: Option<Vec<String>>,
}

/// Compact entity schema summary for a target island.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiEntitySchemaBrief {
    pub entity_id: String,
    pub fields: Vec<FfiCrossIslandFieldSummary>,
}

/// Privacy-safe schema summary of an island (zero user record contents read).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiIslandSchemaBrief {
    pub island_id: String,
    pub name: String,
    pub entities: Vec<FfiEntitySchemaBrief>,
    pub action_ids: Vec<String>,
    pub view_ids: Vec<String>,
    /// Cross-island links recognized from this island's current head IR.
    pub cross_island_links: Vec<FfiCrossIslandLink>,
}

/// Structured degradation status for cross-island read-only queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiQueryDegradationStatus {
    None,
    TargetIslandMissing,
    TargetEntityMissing,
    TargetFieldMissing,
    TargetSchemaIncompatible,
}

impl From<QueryDegradationStatus> for FfiQueryDegradationStatus {
    fn from(v: QueryDegradationStatus) -> Self {
        match v {
            QueryDegradationStatus::None => Self::None,
            QueryDegradationStatus::TargetIslandMissing => Self::TargetIslandMissing,
            QueryDegradationStatus::TargetEntityMissing => Self::TargetEntityMissing,
            QueryDegradationStatus::TargetFieldMissing => Self::TargetFieldMissing,
            QueryDegradationStatus::TargetSchemaIncompatible => Self::TargetSchemaIncompatible,
        }
    }
}

/// Cross-island read-only deep-link instruction returned by `ActionStep::NavigateIsland`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiCrossIslandNavigation {
    pub target_island_id: String,
    pub view_id: Option<String>,
    pub params: HashMap<String, FfiHolmValue>,
}

impl From<CrossIslandNavigation> for FfiCrossIslandNavigation {
    fn from(v: CrossIslandNavigation) -> Self {
        Self {
            target_island_id: v.target_island_id,
            view_id: v.view_id,
            params: holm_btree_to_ffi_map(v.params),
        }
    }
}

/// Flat status union for a single cross-island action step outcome.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiCrossIslandStepStatus {
    Succeeded {
        inserted_record_id: Option<String>,
    },
    DryRunValidated,
    GrantRequired {
        capability: FfiCrossIslandCapability,
        field_names: Vec<String>,
        action_id: Option<String>,
        message: String,
    },
    DepthLimitExceeded {
        depth: u8,
        max_depth: u8,
        message: String,
    },
    TargetIslandMissing {
        message: String,
    },
    TargetMissing {
        message: String,
    },
    TargetSchemaIncompatible {
        message: String,
    },
    InvalidTarget {
        message: String,
    },
    TargetExecutionFailed {
        message: String,
    },
}

impl From<CrossIslandStepStatus> for FfiCrossIslandStepStatus {
    fn from(v: CrossIslandStepStatus) -> Self {
        match v {
            CrossIslandStepStatus::Succeeded { inserted_record_id } => {
                Self::Succeeded { inserted_record_id }
            }
            CrossIslandStepStatus::DryRunValidated => Self::DryRunValidated,
            CrossIslandStepStatus::GrantRequired {
                capability,
                field_names,
                action_id,
                message,
            } => Self::GrantRequired {
                capability: capability.into(),
                field_names,
                action_id,
                message,
            },
            CrossIslandStepStatus::DepthLimitExceeded {
                depth,
                max_depth,
                message,
            } => Self::DepthLimitExceeded {
                depth,
                max_depth,
                message,
            },
            CrossIslandStepStatus::TargetIslandMissing { message } => {
                Self::TargetIslandMissing { message }
            }
            CrossIslandStepStatus::TargetMissing { message } => Self::TargetMissing { message },
            CrossIslandStepStatus::TargetSchemaIncompatible { message } => {
                Self::TargetSchemaIncompatible { message }
            }
            CrossIslandStepStatus::InvalidTarget { message } => Self::InvalidTarget { message },
            CrossIslandStepStatus::TargetExecutionFailed { message } => {
                Self::TargetExecutionFailed { message }
            }
        }
    }
}

/// Per-step cross-island execution outcome (ready for `FfiActionOutcome.cross_island_outcomes`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiCrossIslandStepOutcome {
    pub op: String,
    pub target_island_id: String,
    pub target_entity_or_action: Option<String>,
    pub status: FfiCrossIslandStepStatus,
}

impl From<CrossIslandStepOutcome> for FfiCrossIslandStepOutcome {
    fn from(v: CrossIslandStepOutcome) -> Self {
        Self {
            op: v.op,
            target_island_id: v.target_island_id,
            target_entity_or_action: v.target_entity_or_action,
            status: v.status.into(),
        }
    }
}

/// Aggregation accumulator for a single `(target_island_id, kind)` bucket.
#[derive(Debug, Default)]
struct LinkAggregate {
    subjects: std::collections::BTreeSet<String>,
    count: u32,
}

/// Detects every cross-island structural reference declared by `ir`.
///
/// The source island is `ir.meta.island_id`. Empty or self-targets are skipped,
/// and the result is aggregated by `(target_island_id, kind)` with deduped,
/// sorted subjects and summed occurrence counts.
fn collect_cross_island_links(ir: &IslandIr) -> Vec<FfiCrossIslandLink> {
    let source_island_id = ir.meta.island_id.clone();
    let mut buckets: HashMap<(String, FfiCrossIslandLinkKind), LinkAggregate> = HashMap::new();

    let mut record = |target: &str, kind: FfiCrossIslandLinkKind, subject: Option<&str>| {
        if target.is_empty() || target == source_island_id {
            return;
        }
        let entry = buckets.entry((target.to_string(), kind)).or_default();
        entry.count = entry.count.saturating_add(1);
        if let Some(subject) = subject {
            if !subject.is_empty() {
                entry.subjects.insert(subject.to_string());
            }
        }
    };

    // Read-only cross-island queries: one reference per query spec.
    for query in ir.queries.values() {
        if let Some(target) = query
            .source_island_id
            .as_deref()
            .filter(|id| !id.is_empty())
        {
            record(
                target,
                FfiCrossIslandLinkKind::ReadQuery,
                Some(&query.entity),
            );
        }
    }

    // All action steps, recursively descending into Branch then/else_steps.
    fn walk_steps(
        steps: &[ActionStep],
        source_island_id: &str,
        record: &mut impl FnMut(&str, FfiCrossIslandLinkKind, Option<&str>),
    ) {
        for step in steps {
            match step {
                ActionStep::NavigateIsland {
                    target_island_id, ..
                } => {
                    if !target_island_id.is_empty() && target_island_id != source_island_id {
                        record(target_island_id, FfiCrossIslandLinkKind::Navigate, None);
                    }
                }
                ActionStep::InsertCrossIslandRecord {
                    target_island_id,
                    entity,
                    ..
                } => {
                    if !target_island_id.is_empty() && target_island_id != source_island_id {
                        record(
                            target_island_id,
                            FfiCrossIslandLinkKind::WriteRecord,
                            Some(entity),
                        );
                    }
                }
                ActionStep::DispatchIslandAction {
                    target_island_id,
                    action_id,
                    ..
                } => {
                    if !target_island_id.is_empty() && target_island_id != source_island_id {
                        record(
                            target_island_id,
                            FfiCrossIslandLinkKind::DispatchAction,
                            Some(action_id),
                        );
                    }
                }
                ActionStep::Branch {
                    then, else_steps, ..
                } => {
                    walk_steps(then, source_island_id, record);
                    walk_steps(else_steps, source_island_id, record);
                }
                _ => {}
            }
        }
    }

    for action in ir.actions.values() {
        walk_steps(&action.steps, &source_island_id, &mut record);
    }

    let mut links: Vec<FfiCrossIslandLink> = buckets
        .into_iter()
        .map(|((target_island_id, kind), agg)| FfiCrossIslandLink {
            source_island_id: source_island_id.clone(),
            target_island_id,
            kind,
            target_subjects: agg.subjects.into_iter().collect(),
            reference_count: agg.count,
        })
        .collect();

    links.sort_by(|a, b| {
        a.target_island_id
            .cmp(&b.target_island_id)
            .then_with(|| a.kind.order_rank().cmp(&b.kind.order_rank()))
    });
    links
}

#[uniffi::export]
impl HolmEngine {
    /// Lists local cross-island capability grants, optionally filtered by `source_island_id`.
    pub fn list_cross_island_grants(
        &self,
        source_island_id: Option<String>,
    ) -> Result<Vec<FfiCrossIslandGrant>, HolmFfiError> {
        let storage = self.lock_storage()?;
        let rows = storage.list_cross_island_grants(source_island_id.as_deref())?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Explicitly grants (`enabled = true`) or revokes (`enabled = false`) a local cross-island capability.
    /// Grants stay strictly device-local and are never included in E2EE sync batches.
    pub fn set_cross_island_grant(
        &self,
        source_island_id: String,
        target_island_id: String,
        capability: FfiCrossIslandCapability,
        enabled: bool,
        note: Option<String>,
    ) -> Result<(), HolmFfiError> {
        let storage = self.lock_storage()?;
        storage.set_cross_island_grant(
            &source_island_id,
            &target_island_id,
            capability.into(),
            enabled,
            note.as_deref(),
            now_unix_ms(),
        )?;
        Ok(())
    }

    /// Returns a privacy-safe schema summary for `island_id` (entities, fields, actions, and views).
    pub fn list_island_schema_summary(
        &self,
        island_id: String,
    ) -> Result<FfiIslandSchemaBrief, HolmFfiError> {
        let storage = self.lock_storage()?;
        let head = storage.get_head_revision(&island_id)?;
        let ir: IslandIr =
            serde_json::from_str(&head.ir_json).map_err(|e| HolmFfiError::Runtime {
                message: format!("invalid head IR JSON for island '{island_id}': {e}"),
            })?;

        let entities = ir
            .schema
            .entities
            .iter()
            .map(|(entity_id, entity_spec)| {
                let fields = entity_spec
                    .fields
                    .iter()
                    .map(|(name, spec)| FfiCrossIslandFieldSummary {
                        name: name.clone(),
                        field_type: spec.field_type.into(),
                        required: spec.required,
                        has_default: spec.default.is_some(),
                        enum_values: spec.enum_values.clone(),
                    })
                    .collect();
                FfiEntitySchemaBrief {
                    entity_id: entity_id.clone(),
                    fields,
                }
            })
            .collect();

        let cross_island_links = collect_cross_island_links(&ir);

        Ok(FfiIslandSchemaBrief {
            island_id: ir.meta.island_id,
            name: ir.meta.name,
            entities,
            action_ids: ir.actions.keys().cloned().collect(),
            view_ids: ir.views.keys().cloned().collect(),
            cross_island_links,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAFFEINE_SEED: &str = include_str!("../../../seeds/caffeine_tracker.json");
    const LEDGER_SEED: &str = include_str!("../../../seeds/daily_ledger.json");

    #[test]
    fn grants_lifecycle_and_schema_brief() {
        let engine = HolmEngine::open_in_memory().expect("open engine");
        let src = engine
            .install_seed_if_empty(CAFFEINE_SEED.to_string())
            .expect("install caffeine");
        let dst = engine
            .install_seed_if_empty(LEDGER_SEED.to_string())
            .expect("install ledger");

        assert!(engine
            .list_cross_island_grants(Some(src.clone()))
            .expect("list empty")
            .is_empty());

        engine
            .set_cross_island_grant(
                src.clone(),
                dst.clone(),
                FfiCrossIslandCapability::WriteRecord,
                true,
                Some("coffee auto ledger".to_string()),
            )
            .expect("grant write");

        let grants = engine
            .list_cross_island_grants(Some(src.clone()))
            .expect("list granted");
        assert_eq!(grants.len(), 1);
        assert!(grants[0].is_active);
        assert_eq!(grants[0].target_island_id, dst);
        assert_eq!(grants[0].capability, FfiCrossIslandCapability::WriteRecord);

        // Revoke
        engine
            .set_cross_island_grant(
                src.clone(),
                dst.clone(),
                FfiCrossIslandCapability::WriteRecord,
                false,
                None,
            )
            .expect("revoke write");
        let revoked = engine
            .list_cross_island_grants(Some(src.clone()))
            .expect("list revoked");
        assert_eq!(revoked.len(), 1);
        assert!(!revoked[0].is_active);
        assert!(revoked[0].revoked_at_ms.is_some());

        // Self-grant rejected
        assert!(engine
            .set_cross_island_grant(
                src.clone(),
                src.clone(),
                FfiCrossIslandCapability::DispatchAction,
                true,
                None,
            )
            .is_err());

        // Schema summary returns structure without touching records
        let brief = engine
            .list_island_schema_summary(dst.clone())
            .expect("schema brief");
        assert_eq!(brief.island_id, dst);
        assert!(!brief.entities.is_empty());
        assert!(!brief.action_ids.is_empty());
        assert!(!brief.view_ids.is_empty());

        // Missing island returns NotFound
        assert!(matches!(
            engine.list_island_schema_summary("missing_island".to_string()),
            Err(HolmFfiError::NotFound { .. })
        ));
    }

    const CROSS_ISLAND_LINKS_IR: &str = r#"{
      "ir_version": "1.0",
      "meta": {"island_id": "src_island", "name": "Source Island", "icon": "sparkles", "accent": "blue"},
      "schema": {"entities": {}},
      "queries": {
        "q_read_coffee_1": {"entity": "coffee", "source_island_id": "dst_a"},
        "q_read_coffee_2": {"entity": "coffee", "source_island_id": "dst_a"},
        "q_read_ledger": {"entity": "ledger", "source_island_id": "dst_a"},
        "q_read_b": {"entity": "entries", "source_island_id": "dst_b"},
        "q_self": {"entity": "local", "source_island_id": "src_island"},
        "q_empty_target": {"entity": "ghost", "source_island_id": ""},
        "q_no_source": {"entity": "standalone"}
      },
      "views": {},
      "actions": {
        "act_nav_twice": {"steps": [
          {"op": "navigate_island", "target_island_id": "dst_a"},
          {"op": "navigate_island", "target_island_id": "dst_a"}
        ]},
        "act_write": {"steps": [
          {"op": "insert_cross_island_record", "target_island_id": "dst_a", "entity": "coffee", "data": {}},
          {"op": "insert_cross_island_record", "target_island_id": "dst_a", "entity": "milk", "data": {}}
        ]},
        "act_dispatch_twice": {"steps": [
          {"op": "dispatch_island_action", "target_island_id": "dst_b", "action_id": "sync"},
          {"op": "dispatch_island_action", "target_island_id": "dst_b", "action_id": "sync"}
        ]},
        "act_branch_nested": {"steps": [
          {"op": "branch", "when": "true",
           "then": [{"op": "navigate_island", "target_island_id": "dst_b"}],
           "else_steps": [
             {"op": "insert_cross_island_record", "target_island_id": "dst_b", "entity": "note", "data": {}},
             {"op": "dispatch_island_action", "target_island_id": "dst_a", "action_id": "ping"}
           ]}
        ]},
        "act_self_and_empty": {"steps": [
          {"op": "navigate_island", "target_island_id": "src_island"},
          {"op": "navigate_island", "target_island_id": ""},
          {"op": "insert_cross_island_record", "target_island_id": "src_island", "entity": "x", "data": {}},
          {"op": "dispatch_island_action", "target_island_id": "", "action_id": "ghost"}
        ]}
      }
    }"#;

    #[test]
    fn cross_island_links_aggregate_dedupe_sort_and_skip_self_empty() {
        let ir: IslandIr = serde_json::from_str(CROSS_ISLAND_LINKS_IR).expect("fixture IR parses");
        let links = collect_cross_island_links(&ir);

        let kinds: Vec<(String, FfiCrossIslandLinkKind, Vec<String>, u32)> = links
            .iter()
            .map(|l| {
                (
                    l.target_island_id.clone(),
                    l.kind,
                    l.target_subjects.clone(),
                    l.reference_count,
                )
            })
            .collect();

        assert_eq!(
            kinds,
            vec![
                (
                    "dst_a".to_string(),
                    FfiCrossIslandLinkKind::ReadQuery,
                    vec!["coffee".to_string(), "ledger".to_string()],
                    3
                ),
                (
                    "dst_a".to_string(),
                    FfiCrossIslandLinkKind::Navigate,
                    vec![],
                    2
                ),
                (
                    "dst_a".to_string(),
                    FfiCrossIslandLinkKind::WriteRecord,
                    vec!["coffee".to_string(), "milk".to_string()],
                    2
                ),
                (
                    "dst_a".to_string(),
                    FfiCrossIslandLinkKind::DispatchAction,
                    vec!["ping".to_string()],
                    1
                ),
                (
                    "dst_b".to_string(),
                    FfiCrossIslandLinkKind::ReadQuery,
                    vec!["entries".to_string()],
                    1
                ),
                (
                    "dst_b".to_string(),
                    FfiCrossIslandLinkKind::Navigate,
                    vec![],
                    1
                ),
                (
                    "dst_b".to_string(),
                    FfiCrossIslandLinkKind::WriteRecord,
                    vec!["note".to_string()],
                    1
                ),
                (
                    "dst_b".to_string(),
                    FfiCrossIslandLinkKind::DispatchAction,
                    vec!["sync".to_string()],
                    2
                ),
            ]
        );

        // Every record carries the declaring (source) island id.
        assert!(links.iter().all(|l| l.source_island_id == "src_island"));
    }

    #[test]
    fn schema_summary_reports_links_and_does_not_touch_grants() {
        let engine = HolmEngine::open_in_memory().expect("open engine");
        // Write the fixture straight into storage: Gate 2 rejects self/empty
        // references at authoring time, but the detector still must skip them
        // defensively for any head IR (e.g. older or externally produced rows).
        {
            let storage = engine.lock_storage().expect("lock storage");
            storage
                .install_deterministic_seed(
                    "src_island",
                    "Source Island",
                    CROSS_ISLAND_LINKS_IR,
                    "item106 fixture",
                    now_unix_ms(),
                )
                .expect("install fixture revision");
        }

        // No grants exist before or after summarizing.
        assert!(engine
            .list_cross_island_grants(None)
            .expect("list grants")
            .is_empty());

        let brief = engine
            .list_island_schema_summary("src_island".to_string())
            .expect("schema brief");
        assert_eq!(brief.cross_island_links.len(), 8);
        assert_eq!(
            brief.cross_island_links[0].kind,
            FfiCrossIslandLinkKind::ReadQuery
        );
        assert_eq!(brief.cross_island_links[0].target_island_id, "dst_a");
        assert_eq!(brief.cross_island_links[0].reference_count, 3);
        assert_eq!(
            brief
                .cross_island_links
                .iter()
                .filter(|l| l.target_island_id == "dst_b")
                .count(),
            4
        );

        // Summarization must not auto-create any grant row.
        assert!(engine
            .list_cross_island_grants(None)
            .expect("grants still empty")
            .is_empty());
    }
}
