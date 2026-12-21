//! UniFFI bindings for Holm v0.3.0 Archipelago (cross-island grants, schema briefs, and outcomes).
//!
//! Strictly flat records/enums, zero `serde_json::Value`, zero recursion, and zero network IO.
//! All `cross_island_grants` rows are device-local and never enter E2EE sync batches.

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use holm_ir::IslandIr;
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

        Ok(FfiIslandSchemaBrief {
            island_id: ir.meta.island_id,
            name: ir.meta.name,
            entities,
            action_ids: ir.actions.keys().cloned().collect(),
            view_ids: ir.views.keys().cloned().collect(),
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
}
