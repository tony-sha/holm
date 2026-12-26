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
}
