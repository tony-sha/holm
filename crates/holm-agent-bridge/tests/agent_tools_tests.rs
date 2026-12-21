use holm_agent_bridge::{
    agent_tool_schemas_json, dispatch_agent_tool, estimate_tokens, format_memory_key_slug,
    normalize_set_theme_args, render_compact_tools_menu, undo_agent_action, AgentToolContext,
    AgentToolProfile, AgentToolState, AGENT_LOOP_PROMPT_TOKEN_LIMIT, AGENT_LOOP_SYSTEM_PROMPT,
    AGENT_TOOLS_SCHEMA_TOKEN_LIMIT, AGENT_TOOL_CATALOG, CORE_COMPACT_MENU_TOKEN_LIMIT,
    CORE_TOOLS_SCHEMA_TOKEN_LIMIT, FULL_COMPACT_MENU_TOKEN_LIMIT, SHAPER_PROMPT_TOKEN_BASELINE,
    SHAPER_SYSTEM_PROMPT,
};
use holm_storage::{validate_memory_input, HolmStorage};
use serde_json::json;

#[test]
fn prompt_and_schema_token_budgets_hold() {
    assert!(
        estimate_tokens(SHAPER_SYSTEM_PROMPT) <= SHAPER_PROMPT_TOKEN_BASELINE,
        "SHAPER_SYSTEM_PROMPT must stay <= 1385"
    );
    let agent_prompt_tokens = estimate_tokens(AGENT_LOOP_SYSTEM_PROMPT);
    assert!(
        agent_prompt_tokens <= AGENT_LOOP_PROMPT_TOKEN_LIMIT,
        "AGENT_LOOP_SYSTEM_PROMPT tokens {agent_prompt_tokens} > {AGENT_LOOP_PROMPT_TOKEN_LIMIT}"
    );
    let full_schema_tokens = estimate_tokens(&agent_tool_schemas_json(AgentToolProfile::Full));
    assert!(
        full_schema_tokens <= AGENT_TOOLS_SCHEMA_TOKEN_LIMIT,
        "Full tool schema tokens {full_schema_tokens} > {AGENT_TOOLS_SCHEMA_TOKEN_LIMIT}"
    );
    let core_schema_tokens = estimate_tokens(&agent_tool_schemas_json(AgentToolProfile::Core));
    assert!(
        core_schema_tokens <= CORE_TOOLS_SCHEMA_TOKEN_LIMIT,
        "Core tool schema tokens {core_schema_tokens} > {CORE_TOOLS_SCHEMA_TOKEN_LIMIT}"
    );
    let full_menu_tokens = estimate_tokens(&render_compact_tools_menu(AgentToolProfile::Full));
    assert!(
        full_menu_tokens <= FULL_COMPACT_MENU_TOKEN_LIMIT,
        "Full compact menu tokens {full_menu_tokens} > {FULL_COMPACT_MENU_TOKEN_LIMIT}"
    );
    let core_menu_tokens = estimate_tokens(&render_compact_tools_menu(AgentToolProfile::Core));
    assert!(
        core_menu_tokens <= CORE_COMPACT_MENU_TOKEN_LIMIT,
        "Core compact menu tokens {core_menu_tokens} > {CORE_COMPACT_MENU_TOKEN_LIMIT}"
    );
    assert_eq!(AGENT_TOOL_CATALOG.len(), 26);
}

#[test]
fn memory_key_slug_is_short_and_digit_free() {
    let long_island = "a".repeat(48);
    let slug = format_memory_key_slug(Some(&format!("island:{long_island}")), "偏好紧凑布局");
    assert_eq!(slug.len(), 23);
    assert!(slug.starts_with("i:"));
    assert!(slug.bytes().all(|b| !b.is_ascii_digit()));
    validate_memory_input(&slug, "偏好紧凑布局").unwrap();

    let global_slug = format_memory_key_slug(None, "喜欢原声极简");
    assert_eq!(global_slug.len(), 14);
    assert!(global_slug.starts_with("g:"));
    assert!(global_slug.bytes().all(|b| !b.is_ascii_digit()));
    validate_memory_input(&global_slug, "喜欢原声极简").unwrap();
}

#[test]
fn set_theme_normalizes_aliases_to_canonical_fields() {
    let patch = normalize_set_theme_args(&json!({
        "island_id": "coffee",
        "style": "复古掌机",
        "accent_color": "amber",
        "font": "mono",
        "surface": "flat"
    }))
    .unwrap();
    assert_eq!(patch.get("style"), Some(&json!("retro_arcade")));
    assert_eq!(patch.get("accent"), Some(&json!("amber")));
    assert_eq!(patch.get("typography"), Some(&json!("mono")));
    assert_eq!(patch.get("surface"), Some(&json!("flat")));
    assert!(!patch.contains_key("accent_color"));
    assert!(!patch.contains_key("font"));
    assert!(!patch.contains_key("island_id"));
}

#[test]
fn save_memory_todo_and_reminder_roundtrip_with_undo() {
    let storage = HolmStorage::open_in_memory().unwrap();
    let mut state = AgentToolState::new();
    let ctx = AgentToolContext {
        now_ms: 1_700_000_000_000,
        locale: "zh-Hans".to_string(),
        ..Default::default()
    };

    let mem_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "save_memory",
        &json!({ "category": "style_layout", "content": "卡片尽量紧凑", "scope": "island:coffee_radar" }).to_string(),
    );
    assert!(mem_out.ok);
    assert!(mem_out.undo_token.is_some());
    assert!(undo_agent_action(
        &storage,
        &mut state,
        mem_out.undo_token.as_deref().unwrap(),
        ctx.now_ms + 1
    )
    .unwrap());
    assert!(storage.list_shaper_memories(false).unwrap().is_empty());

    let todo_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "create_todo",
        &json!({ "title": "买咖啡豆" }).to_string(),
    );
    assert!(todo_out.ok);
    let past_rem = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "schedule_reminder",
        &json!({ "title": "过去提醒", "trigger_at": ctx.now_ms - 1_000 }).to_string(),
    );
    assert!(!past_rem.ok);
    assert_eq!(past_rem.error_code.as_deref(), Some("PAST_TIME"));

    let ok_rem = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "schedule_reminder",
        &json!({ "title": "喝水", "trigger_at": ctx.now_ms + 60_000 }).to_string(),
    );
    assert!(ok_rem.ok);
    let v: serde_json::Value = serde_json::from_str(&ok_rem.payload_json).unwrap();
    assert!(v["identifier"]
        .as_str()
        .unwrap()
        .starts_with("holm.rem.agent."));
    assert_eq!(v["island_id"].as_str(), Some("__global__"));
    assert_eq!(v["deep_link_url"].as_str(), Some("holm://todos"));
}
