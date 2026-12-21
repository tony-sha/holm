//! Contract skeleton for Ask -> Pin to Island mini-widgets (implemented by WS-A).

use holm_ir::{PatchBundle, QuerySpec, ViewNode};
use serde::{Deserialize, Serialize};

/// Supported inline mini-widget kinds rendered inside agent chat bubbles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MiniWidgetKind {
    MetricCard,
    VisualPlot,
    ProgressBar,
}

/// Declarative mini-widget payload stored inside `agent_messages.ui_meta_json`
/// (must stay `< 65_536 B`, zero `attachment_id`, zero base64).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MiniWidgetPayload {
    pub widget_kind: MiniWidgetKind,
    pub target_island_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_query_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_query: Option<QuerySpec>,
    pub preview_node: ViewNode,
    pub pin_node: ViewNode,
}

/// Builds a deterministic `PatchBundle` (using `PatchOp::UiInsertNode`) to pin `payload`
/// onto `target_island_id`'s home view. Full implementation lands in WS-A.
pub fn prepare_pin_mini_widget(
    island_id: &str,
    payload: &MiniWidgetPayload,
) -> Result<PatchBundle, String> {
    let _ = (island_id, payload);
    Err("pin_widget_not_implemented".to_string())
}
