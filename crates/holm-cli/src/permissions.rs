//! Local-only MCP permission enforcement (Design v2 P0-4).
//!
//! Enforces strict least-privilege defaults:
//! - Missing `mcp_island_permissions` rows default to `(can_read = 1, can_write_data = 0, can_shape_island = 0)`.
//! - `can_read = 0` completely hides island metadata and records from all read-only tools.
//! - `create_island` unconditionally locks new islands to `(1, 0, 0)` (blocks self-escalation).

use holm_storage::HolmStorage;

use crate::error::CliError;
use crate::tools::ToolConfig;

/// Note stored on permission rows locked by `create_island`.
pub const NEW_ISLAND_LOCK_NOTE: &str = "created via mcp; least-privilege lock (1,0,0)";

/// Returns `true` when `island_id` allows external assistant read access.
pub fn is_island_readable(storage: &HolmStorage, island_id: &str) -> Result<bool, CliError> {
    let perm = storage
        .get_mcp_island_permission(island_id)
        .map_err(CliError::storage)?;
    Ok(perm.can_read)
}

/// Checks `can_read = 1` for `island_id`.
/// On denial, returns a generic message that never leaks island name, description, or record count.
pub fn check_read_permission(storage: &HolmStorage, island_id: &str) -> Result<(), CliError> {
    if !is_island_readable(storage, island_id)? {
        return Err(CliError::permission_denied(
            "Island is hidden or not authorized for external assistant read access",
        ));
    }
    Ok(())
}

/// Checks both global `--allow-write` and per-island `can_write_data = 1`.
pub fn check_write_permission(
    config: &ToolConfig,
    storage: &HolmStorage,
    island_id: &str,
) -> Result<(), CliError> {
    if !config.allow_write {
        return Err(CliError::permission_denied(
            "Write access is disabled in read-only mode; restart holm mcp with --allow-write",
        ));
    }
    let perm = storage
        .get_mcp_island_permission(island_id)
        .map_err(CliError::storage)?;
    if !perm.can_write_data {
        return Err(CliError::permission_denied(format!(
            "External assistant write permission (can_write_data) is not granted for island '{island_id}'. Enable it in Holm Settings -> External Assistants."
        )));
    }
    Ok(())
}

/// Checks both global `--allow-shape` and per-island `can_shape_island = 1`.
pub fn check_shape_permission(
    config: &ToolConfig,
    storage: &HolmStorage,
    island_id: &str,
) -> Result<(), CliError> {
    if !config.allow_shape {
        return Err(CliError::permission_denied(
            "Island shaping is disabled; restart holm mcp with --allow-shape",
        ));
    }
    let perm = storage
        .get_mcp_island_permission(island_id)
        .map_err(CliError::storage)?;
    if !perm.can_shape_island {
        return Err(CliError::permission_denied(format!(
            "External assistant shape permission (can_shape_island) is not granted for island '{island_id}'. Enable it in Holm Settings -> External Assistants."
        )));
    }
    Ok(())
}

/// Unconditionally locks a newly created island's MCP permissions to
/// `(can_read = true, can_write_data = false, can_shape_island = false)`.
///
/// External MCP clients are strictly forbidden from granting themselves write or shape access.
pub fn lock_new_island_permissions(
    storage: &HolmStorage,
    island_id: &str,
    now_ms: i64,
) -> Result<(), CliError> {
    storage
        .set_mcp_island_permission(
            island_id,
            true,
            false,
            false,
            now_ms,
            Some(NEW_ISLAND_LOCK_NOTE),
        )
        .map_err(CliError::storage)?;
    Ok(())
}
