use holm_agent_bridge::{
    dispatch_readonly_routine_tool, estimate_tokens, get_ir_guide_slice, AgentToolContext,
    AgentToolState, AGENT_LOOP_SYSTEM_PROMPT, SHAPER_PROMPT_TOKEN_BASELINE, SHAPER_SYSTEM_PROMPT,
};
use holm_storage::HolmStorage;

#[test]
fn v060_phase0_get_ir_guide_slices_and_prompt_ratchets() {
    let shaper_tokens = estimate_tokens(SHAPER_SYSTEM_PROMPT);
    assert!(
        shaper_tokens <= SHAPER_PROMPT_TOKEN_BASELINE && shaper_tokens <= 1_385,
        "SHAPER_SYSTEM_PROMPT grew: {shaper_tokens}"
    );
    let agent_tokens = estimate_tokens(AGENT_LOOP_SYSTEM_PROMPT);
    assert!(
        agent_tokens <= 950,
        "AGENT_LOOP_SYSTEM_PROMPT grew: {agent_tokens}"
    );

    for topic in [
        "archetypes",
        "node_style",
        "layout_v1",
        "micro_atoms",
        "visual_plot",
        "living_primitives",
    ] {
        let slice = get_ir_guide_slice(topic);
        let tokens = estimate_tokens(slice);
        assert!(
            tokens <= 600,
            "get_ir_guide({topic}) exceeded 600 tokens: {tokens}"
        );
        assert!(
            !slice.contains("Island IR sections:"),
            "get_ir_guide({topic}) fell back to default"
        );
    }
}

#[test]
fn v060_phase0_readonly_routine_dispatcher_blocks_write_tools() {
    let storage = HolmStorage::open_in_memory().unwrap();
    let mut state = AgentToolState::new();
    let ctx = AgentToolContext {
        active_island_id: None,
        focused_node_id: None,
        focused_record_id: None,
        attached_image_ref: None,
        attachments_root: None,
        allowed_export_roots: Vec::new(),
        session_id: None,
        now_ms: 1_765_950_000_000,
        tz_offset_secs: 0,
        locale: "zh".to_string(),
        run_mutation_count: 0,
        platform_uses_file_picker: false,
        user_turn_text: None,
        user_turn_has_image: false,
    };

    for forbidden in [
        "add_record",
        "delete_record",
        "update_record",
        "set_theme",
        "shape_island",
        "export_html",
    ] {
        let out = dispatch_readonly_routine_tool(&storage, &mut state, &ctx, forbidden, "{}");
        assert!(!out.ok, "write tool {forbidden} must be blocked");
        assert_eq!(out.error_code.as_deref(), Some("routine_tool_forbidden"));
    }

    let ok_out = dispatch_readonly_routine_tool(&storage, &mut state, &ctx, "list_islands", "{}");
    assert!(ok_out.ok, "read-only tool list_islands must succeed");
}
