//! Purely additive UniFFI bindings for Holm v1.1.0 local bidirectional MCP decision panels
//! (`mcp_panel_requests`) and content-change watermark (anti-self-wake).
//!
//! INVARIANT: All panel mutations are strictly local-only and never write to `oplog`.

use holm_storage::McpPanelRequestRow;

use crate::{HolmEngine, HolmFfiError};

/// Flat UniFFI representation of a pending `mcp_panel_requests` row.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiMcpPanelRequest {
    pub request_id: String,
    pub client_name: String,
    pub panel_kind: String,
    pub title: String,
    pub summary: String,
    pub island_id: Option<String>,
    pub payload_json: String,
    pub status: String,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
}

impl From<McpPanelRequestRow> for FfiMcpPanelRequest {
    fn from(row: McpPanelRequestRow) -> Self {
        Self {
            request_id: row.request_id,
            client_name: row.client_name,
            panel_kind: row.panel_kind,
            title: row.title,
            summary: row.summary,
            island_id: row.island_id,
            payload_json: row.payload_json,
            status: row.status,
            created_at_ms: row.created_at_ms,
            expires_at_ms: row.expires_at_ms,
        }
    }
}

/// Flat UniFFI representation of a resolved `mcp_panel_requests` history item.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiMcpPanelHistoryItem {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub summary: String,
    pub island_id: Option<String>,
    pub status: String,
    pub response_json: Option<String>,
    pub created_at_ms: i64,
    pub resolved_at_ms: Option<i64>,
}

impl From<McpPanelRequestRow> for FfiMcpPanelHistoryItem {
    fn from(row: McpPanelRequestRow) -> Self {
        Self {
            id: row.request_id,
            kind: row.panel_kind,
            title: row.title,
            summary: row.summary,
            island_id: row.island_id,
            status: row.status,
            response_json: row.response_json,
            created_at_ms: row.created_at_ms,
            resolved_at_ms: row.resolved_at_ms,
        }
    }
}

#[uniffi::export]
impl HolmEngine {
    /// Lists all active (`status = 'pending' AND expires_at_ms > now_ms`) MCP decision panel
    /// requests in FIFO order (`created_at_ms ASC`). Strictly read-only.
    pub fn list_pending_mcp_panel_requests(
        &self,
        now_ms: i64,
    ) -> Result<Vec<FfiMcpPanelRequest>, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage
            .list_pending_mcp_panel_requests(now_ms)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// Atomically transitions a `'pending'` MCP panel request to a terminal status
    /// (`'submitted' | 'cancelled' | 'timed_out' | 'superseded'`). Returns `true` iff this call
    /// won the single-resolution transition (anti-replay). Never writes to `oplog`.
    pub fn resolve_mcp_panel_request(
        &self,
        request_id: String,
        status: String,
        response_json: Option<String>,
        now_ms: i64,
    ) -> Result<bool, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage.resolve_mcp_panel_request(
            &request_id,
            &status,
            response_json.as_deref(),
            now_ms,
        )?)
    }

    /// Atomically marks all expired pending MCP panel requests (`expires_at_ms <= now_ms`)
    /// as `'timed_out'`. Returns the number of expired rows. Never writes to `oplog`.
    pub fn dismiss_all_expired_mcp_panel_requests(&self, now_ms: i64) -> Result<u32, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage.expire_stale_mcp_panel_requests(now_ms)?)
    }

    /// Returns a deterministic read-only watermark over synced/content tables (`oplog`, `islands`,
    /// `records`, `revisions`), strictly excluding local-only `mcp_panel_requests` and `mcp_audit_log`.
    pub fn get_content_change_watermark(&self) -> Result<String, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage.get_content_change_watermark()?)
    }

    /// Lists resolved (non-`'pending'`) MCP decision panel requests ordered newest-first,
    /// clamping `limit` to `1..=200`. Strictly read-only.
    pub fn list_recent_mcp_panel_requests(
        &self,
        limit: u32,
    ) -> Result<Vec<FfiMcpPanelHistoryItem>, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage
            .list_recent_mcp_panel_requests(limit)?
            .into_iter()
            .map(Into::into)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_storage::NewMcpPanelRequest;

    #[test]
    fn ffi_list_recent_mcp_panel_requests_maps_resolved_history() {
        let engine = HolmEngine::open_in_memory().expect("open in-memory engine");
        {
            let storage = engine.lock_storage().expect("lock storage");
            storage
                .insert_mcp_panel_request(NewMcpPanelRequest {
                    request_id: Some("hist_1"),
                    client_name: "claude-code",
                    panel_kind: "decision",
                    title: "Palette Choice",
                    summary: "Pick accent",
                    island_id: Some("agent_approvals"),
                    payload_json: "{}",
                    created_at_ms: 1_000,
                    expires_at_ms: 90_000,
                })
                .expect("insert");
            assert!(storage
                .resolve_mcp_panel_request(
                    "hist_1",
                    "submitted",
                    Some("{\"action_id\":\"confirm\"}"),
                    1_500
                )
                .expect("resolve"));
        }

        let history = engine
            .list_recent_mcp_panel_requests(10)
            .expect("list history");
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].id, "hist_1");
        assert_eq!(history[0].kind, "decision");
        assert_eq!(history[0].status, "submitted");
        assert_eq!(history[0].island_id.as_deref(), Some("agent_approvals"));
        assert_eq!(history[0].resolved_at_ms, Some(1_500));
    }
}
