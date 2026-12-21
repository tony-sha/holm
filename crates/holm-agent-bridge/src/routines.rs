//! Contract skeleton for strictly read-only proactive Agent Routines (implemented by WS-A).

use holm_storage::HolmStorage;

use crate::agent_tools::{AgentToolContext, AgentToolOutput, AgentToolSideEffect, AgentToolState};

/// Hardcoded allowlist of read-only tools permitted inside proactive routines.
pub const ROUTINE_READONLY_TOOLS: &[&str] = &[
    "list_islands",
    "get_island_schema",
    "query_records",
    "aggregate_records",
    "get_recent_activity",
    "list_todos",
];

/// Hard-isolated read-only tool dispatcher for proactive routines.
/// Rejects every tool outside [`ROUTINE_READONLY_TOOLS`] at the entry boundary.
pub fn dispatch_readonly_routine_tool(
    storage: &HolmStorage,
    state: &mut AgentToolState,
    ctx: &AgentToolContext,
    tool_name: &str,
    args_json: &str,
) -> AgentToolOutput {
    if !ROUTINE_READONLY_TOOLS.contains(&tool_name) {
        return AgentToolOutput::err(
            tool_name,
            AgentToolSideEffect::Read,
            "routine_tool_forbidden",
            "proactive routines may only invoke hardcoded read-only tools",
        );
    }
    crate::agent_tools::dispatch_agent_tool(storage, state, ctx, tool_name, args_json)
}
