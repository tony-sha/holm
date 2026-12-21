//! Flat UniFFI bindings for multi-island Today Space pins (SQLite v8, strictly local).

use holm_storage::TodaySpacePinRow;

use crate::{current_unix_ms, HolmEngine, HolmFfiError};

/// Flat UniFFI representation of a pinned island inside Today Space.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiTodaySpacePin {
    pub island_id: String,
    pub sort_order: i64,
    pub tile_span: String,
    pub show_live_vector: bool,
    pub pinned_at: i64,
}

impl From<TodaySpacePinRow> for FfiTodaySpacePin {
    fn from(v: TodaySpacePinRow) -> Self {
        Self {
            island_id: v.island_id,
            sort_order: v.sort_order,
            tile_span: v.tile_span,
            show_live_vector: v.show_live_vector,
            pinned_at: v.pinned_at,
        }
    }
}

#[uniffi::export]
impl HolmEngine {
    /// Lists all islands pinned to Today Space ordered by `(sort_order ASC, pinned_at ASC)`.
    pub fn list_today_space_pins(&self) -> Result<Vec<FfiTodaySpacePin>, HolmFfiError> {
        let storage = self.lock_storage()?;
        let rows = storage.list_today_space_pins()?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Pins or updates an island inside Today Space (`tile_span` in `"1" | "2" | "full"`).
    pub fn upsert_today_space_pin(
        &self,
        island_id: String,
        sort_order: i64,
        tile_span: String,
        show_live_vector: bool,
    ) -> Result<FfiTodaySpacePin, HolmFfiError> {
        let storage = self.lock_storage()?;
        let row = storage.upsert_today_space_pin(
            &island_id,
            sort_order,
            &tile_span,
            show_live_vector,
            current_unix_ms(),
        )?;
        Ok(row.into())
    }

    /// Removes an island pin from Today Space.
    pub fn remove_today_space_pin(&self, island_id: String) -> Result<bool, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage.remove_today_space_pin(&island_id)?)
    }
}
