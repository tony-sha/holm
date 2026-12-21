//! Flat UniFFI admin bindings for local MCP permissions, paginated audit log queries,
//! one-click revision rollback, and one-click soft-deleted record restoration (WS-C).
//!
//! All `mcp_island_permissions` and `mcp_audit_log` mutations are strictly local-only
//! and never write to `oplog`.

use holm_ir::IslandIr;
use holm_validator::validate_rollback;

use crate::types::{FfiMcpAuditLogEntry, FfiMcpIslandPermission, FfiRevisionInfo};
use crate::{format_diagnostics, HolmEngine, HolmFfiError};

/// Maximum audit log rows returned in a single page query.
pub const MAX_MCP_AUDIT_PAGE_LIMIT: u32 = 500;

/// Paginated response over `mcp_audit_log` ordered newest-first.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiMcpAuditPage {
    pub items: Vec<FfiMcpAuditLogEntry>,
    pub total_returned: u32,
    pub offset: u32,
    pub limit: u32,
    pub has_more: bool,
}

/// Active island joined with its effective local MCP permission flags.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiMcpAdminIslandRow {
    pub island_id: String,
    pub name: String,
    pub record_count: u64,
    pub can_read: bool,
    pub can_write_data: bool,
    pub can_shape_island: bool,
    pub updated_at: i64,
    pub note: Option<String>,
}

/// Extracts `entity=<name>` encoded by `holm-cli`'s `delete_record` audit summary.
pub(crate) fn extract_entity_from_audit_summary(summary: &str) -> Option<String> {
    let marker = "entity=";
    let pos = summary.find(marker)?;
    let rest = &summary[pos + marker.len()..];
    let token: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if token.is_empty() {
        None
    } else {
        Some(token)
    }
}

#[uniffi::export]
impl HolmEngine {
    /// Lists all active islands joined with their effective local MCP permissions
    /// (defaulting to `(can_read=true, can_write_data=false, can_shape_island=false)`).
    pub fn list_mcp_admin_islands(&self) -> Result<Vec<FfiMcpAdminIslandRow>, HolmFfiError> {
        let storage = self.lock_storage()?;
        let islands = storage.list_islands()?;
        let counts = storage.count_active_records_by_island()?;
        let mut out = Vec::with_capacity(islands.len());

        for island in islands {
            let perm = storage.get_mcp_island_permission(&island.island_id)?;
            let record_count = counts.get(&island.island_id).copied().unwrap_or(0);
            out.push(FfiMcpAdminIslandRow {
                island_id: island.island_id,
                name: island.name,
                record_count,
                can_read: perm.can_read,
                can_write_data: perm.can_write_data,
                can_shape_island: perm.can_shape_island,
                updated_at: perm.updated_at,
                note: perm.note,
            });
        }
        Ok(out)
    }

    /// Queries `mcp_audit_log` newest-first with deterministic pagination.
    pub fn list_mcp_audit_logs_paged(
        &self,
        island_id: Option<String>,
        offset: u32,
        limit: u32,
    ) -> Result<FfiMcpAuditPage, HolmFfiError> {
        let safe_limit = limit.clamp(1, MAX_MCP_AUDIT_PAGE_LIMIT);
        let fetch_count = offset
            .saturating_add(safe_limit)
            .saturating_add(1)
            .min(holm_storage::MAX_MCP_AUDIT_LOG_ROWS as u32);

        let storage = self.lock_storage()?;
        let all = storage.list_mcp_audit_logs(island_id.as_deref(), fetch_count)?;
        let start = usize::try_from(offset).unwrap_or(usize::MAX);
        let take = usize::try_from(safe_limit).unwrap_or(0);

        let has_more = all.len() > start.saturating_add(take);
        let page_items: Vec<FfiMcpAuditLogEntry> = all
            .into_iter()
            .skip(start)
            .take(take)
            .map(Into::into)
            .collect();
        let total_returned = u32::try_from(page_items.len()).unwrap_or(u32::MAX);

        Ok(FfiMcpAuditPage {
            items: page_items,
            total_returned,
            offset,
            limit: safe_limit,
            has_more,
        })
    }

    /// Resets an island's local MCP permissions to strict least-privilege `(1, 0, 0)`.
    /// Never writes to `oplog`.
    pub fn reset_mcp_island_permissions(
        &self,
        island_id: String,
        now_ms: i64,
    ) -> Result<FfiMcpIslandPermission, HolmFfiError> {
        let storage = self.lock_storage()?;
        let perm = storage.set_mcp_island_permission(
            &island_id,
            true,
            false,
            false,
            now_ms,
            Some("reset to least-privilege default"),
        )?;
        Ok(perm.into())
    }

    /// Rolls back an island to `before_rev_id` after Gate 2 + Gate 3 validation,
    /// and marks the originating `mcp_audit_log` entry as `'rolled_back'`.
    pub fn rollback_mcp_audit_revision(
        &self,
        audit_id: String,
        island_id: String,
        before_rev_id: String,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiRevisionInfo, HolmFfiError> {
        let storage = self.lock_storage()?;
        let Some(target_rev) = storage.get_revision(&before_rev_id)? else {
            return Err(HolmFfiError::NotFound {
                message: format!("revision '{before_rev_id}' not found"),
            });
        };
        if target_rev.island_id != island_id {
            return Err(HolmFfiError::NotFound {
                message: format!(
                    "revision '{before_rev_id}' does not belong to island '{island_id}'"
                ),
            });
        }

        let target_ir: IslandIr =
            serde_json::from_str(&target_rev.ir_json).map_err(|e| HolmFfiError::Runtime {
                message: format!("invalid target revision IR JSON: {e}"),
            })?;
        let report = validate_rollback(&target_ir, &storage, now_ms, tz_offset_secs);
        if !report.is_valid() {
            return Err(HolmFfiError::ValidationFailed {
                message: format_diagnostics(&report.errors),
            });
        }

        let new_head = storage.append_rollback_revision(&island_id, &before_rev_id, now_ms)?;
        let _ = storage.update_mcp_audit_log_status(&audit_id, "rolled_back")?;
        Ok(new_head.into())
    }

    /// One-click restores a soft-deleted record referenced by an audit entry via
    /// `HolmStorage::restore_record`, resolving `entity_id` from the caller, the audit summary,
    /// or by scanning the island's declared entities. Marks the audit entry `'restored'`.
    /// Returns the resolved `entity_id`.
    pub fn restore_mcp_audit_record(
        &self,
        audit_id: String,
        island_id: String,
        entity_id: Option<String>,
        record_id: String,
        now_ms: i64,
    ) -> Result<String, HolmFfiError> {
        let storage = self.lock_storage()?;
        let resolved_entity = if let Some(explicit) = entity_id.filter(|s| !s.trim().is_empty()) {
            explicit
        } else {
            let from_audit = storage
                .list_mcp_audit_logs(
                    Some(&island_id),
                    holm_storage::MAX_MCP_AUDIT_LOG_ROWS as u32,
                )?
                .into_iter()
                .find(|entry| entry.audit_id == audit_id)
                .and_then(|entry| extract_entity_from_audit_summary(&entry.summary));

            if let Some(ent) = from_audit {
                ent
            } else {
                let head = storage.get_head_revision(&island_id)?;
                let ir: IslandIr =
                    serde_json::from_str(&head.ir_json).map_err(|e| HolmFfiError::Runtime {
                        message: format!("invalid head IR JSON: {e}"),
                    })?;
                let mut found = None;
                for ent_name in ir.schema.entities.keys() {
                    if let Some(rec) = storage.get_record(&island_id, ent_name, &record_id)? {
                        if rec.deleted_at.is_some() {
                            found = Some(ent_name.clone());
                            break;
                        }
                    }
                }
                found.ok_or_else(|| HolmFfiError::NotFound {
                    message: format!(
                        "could not locate deleted record '{record_id}' in island '{island_id}'"
                    ),
                })?
            }
        };

        storage.restore_record(&island_id, &resolved_entity, &record_id, now_ms)?;
        let _ = storage.update_mcp_audit_log_status(&audit_id, "restored")?;
        Ok(resolved_entity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_runtime::value::ir_entity_binding;
    use holm_storage::{op_kind, NewMcpAuditLogEntry};
    use serde_json::json;
    use std::collections::BTreeMap;

    fn seed_ir(island_id: &str, name: &str) -> String {
        serde_json::to_string(&json!({
            "ir_version": "0.5",
            "meta": {
                "island_id": island_id,
                "name": name,
                "description": "admin test",
                "icon": "book",
                "accent": "indigo",
                "capabilities": []
            },
            "schema": {
                "entities": {
                    "note": {
                        "label": "Note",
                        "fields": {
                            "title": { "field_type": "text", "required": true, "index_slot": "text_1" }
                        }
                    }
                }
            },
            "state": {},
            "queries": {
                "all_notes": { "entity": "note", "limit": 100 }
            },
            "views": {
                "home": {
                    "id": "home",
                    "type": "page",
                    "title": name,
                    "children": [
                        {
                            "id": "note_list",
                            "type": "list",
                            "data": "queries.all_notes",
                            "item_template": {
                                "id": "note_row",
                                "type": "record_row",
                                "title": "{{item.title}}"
                            },
                            "empty_state": {
                                "id": "note_empty",
                                "type": "empty_state",
                                "title": "Empty"
                            }
                        }
                    ]
                }
            },
            "actions": {}
        }))
        .unwrap()
    }

    #[test]
    fn extract_entity_parses_summary_cleanly() {
        assert_eq!(
            extract_entity_from_audit_summary("soft_delete entity=drink_log"),
            Some("drink_log".to_string())
        );
        assert_eq!(
            extract_entity_from_audit_summary("entity=my-items ok"),
            Some("my-items".to_string())
        );
        assert_eq!(extract_entity_from_audit_summary("no entity here"), None);
    }

    #[test]
    fn mcp_admin_permissions_paging_rollback_and_restore_end_to_end() {
        let engine = HolmEngine::open_in_memory().expect("open in-memory");
        let ir1 = seed_ir("alpha", "Alpha");
        let rev1 = {
            let st = engine.lock_storage().unwrap();
            let r1 = st
                .create_island("alpha", "Alpha", &ir1, "init", 1_000)
                .expect("create alpha");
            let ir2 = ir1.replace("\"Alpha\"", "\"Alpha v2\"");
            let r2 = st
                .commit_revision(
                    "alpha",
                    Some("Alpha v2"),
                    &ir2,
                    None,
                    "rename",
                    false,
                    2_000,
                )
                .expect("commit rev2");

            let oplog_before = st.list_oplog("alpha", false).unwrap().len();
            st.set_mcp_island_permission("alpha", true, true, true, 3_000, Some("trusted"))
                .expect("set perms");
            assert_eq!(st.list_oplog("alpha", false).unwrap().len(), oplog_before);

            let parsed_ir: IslandIr = serde_json::from_str(&ir1).unwrap();
            let binding = ir_entity_binding(&parsed_ir, "note");
            let mut payload = BTreeMap::new();
            payload.insert("title".to_string(), json!("Hello"));
            let rec = st
                .insert_record("alpha", "note", r2.schema_rev, payload, &binding, 4_000)
                .expect("insert");
            st.soft_delete_record("alpha", "note", &rec.record_id, 5_000)
                .expect("soft delete");

            let a_shape = st
                .append_mcp_audit_log(NewMcpAuditLogEntry {
                    ts_ms: 2_500,
                    client_name: "cursor",
                    tool_name: "patch_island",
                    island_id: Some("alpha"),
                    target_id: Some(&r2.rev_id),
                    action_kind: "shape_island",
                    before_rev_id: Some(&r1.rev_id),
                    after_rev_id: Some(&r2.rev_id),
                    status: "ok",
                    summary: "renamed alpha",
                    error_code: None,
                })
                .expect("audit shape");
            let a_del = st
                .append_mcp_audit_log(NewMcpAuditLogEntry {
                    ts_ms: 5_000,
                    client_name: "cursor",
                    tool_name: "delete_record",
                    island_id: Some("alpha"),
                    target_id: Some(&rec.record_id),
                    action_kind: "write_data",
                    before_rev_id: None,
                    after_rev_id: None,
                    status: "ok",
                    summary: "soft_delete entity=note",
                    error_code: None,
                })
                .expect("audit del");
            let _ = st
                .append_mcp_audit_log(NewMcpAuditLogEntry {
                    ts_ms: 6_000,
                    client_name: "cursor",
                    tool_name: "list_islands",
                    island_id: None,
                    target_id: None,
                    action_kind: "read",
                    before_rev_id: None,
                    after_rev_id: None,
                    status: "ok",
                    summary: "listed",
                    error_code: None,
                })
                .expect("audit list");

            (r1.rev_id, rec.record_id, a_shape.audit_id, a_del.audit_id)
        };

        // 1. Admin island list joins effective permissions
        let rows = engine.list_mcp_admin_islands().expect("list admin islands");
        assert_eq!(rows.len(), 1);
        assert!(rows[0].can_write_data);
        assert!(rows[0].can_shape_island);

        // 2. Paginated audit query
        let page1 = engine
            .list_mcp_audit_logs_paged(None, 0, 2)
            .expect("page 1");
        assert_eq!(page1.total_returned, 2);
        assert!(page1.has_more);
        let page2 = engine
            .list_mcp_audit_logs_paged(None, 2, 2)
            .expect("page 2");
        assert_eq!(page2.total_returned, 1);
        assert!(!page2.has_more);

        // 3. Rollback revision marks audit row 'rolled_back'
        let rolled = engine
            .rollback_mcp_audit_revision(
                rev1.2.clone(),
                "alpha".to_string(),
                rev1.0.clone(),
                7_000,
                0,
            )
            .expect("rollback");
        assert_eq!(rolled.island_id, "alpha");

        // 4. Restore soft-deleted record resolves entity from audit summary & marks 'restored'
        let ent = engine
            .restore_mcp_audit_record(
                rev1.3.clone(),
                "alpha".to_string(),
                None,
                rev1.1.clone(),
                8_000,
            )
            .expect("restore record");
        assert_eq!(ent, "note");

        {
            let st = engine.lock_storage().unwrap();
            let rec = st.get_record("alpha", "note", &rev1.1).unwrap().unwrap();
            assert!(rec.deleted_at.is_none());
            let oplog = st.list_oplog("alpha", false).unwrap();
            assert_eq!(oplog.last().unwrap().op_kind, op_kind::RECORD_UPSERT);

            let logs = st.list_mcp_audit_logs(Some("alpha"), 10).unwrap();
            assert_eq!(
                logs.iter().find(|l| l.audit_id == rev1.2).unwrap().status,
                "rolled_back"
            );
            assert_eq!(
                logs.iter().find(|l| l.audit_id == rev1.3).unwrap().status,
                "restored"
            );
        }

        // 5. Reset permissions back to (1, 0, 0)
        let reset = engine
            .reset_mcp_island_permissions("alpha".to_string(), 9_000)
            .expect("reset");
        assert!(reset.can_read);
        assert!(!reset.can_write_data);
        assert!(!reset.can_shape_island);
    }
}
