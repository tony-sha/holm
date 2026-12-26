use holm_agent_bridge::{
    agent_tool_schemas_for_mode, agent_tool_schemas_json, agent_tool_schemas_json_for_mode,
    dispatch_agent_tool, estimate_tokens, format_memory_key_slug, get_ir_guide_slice,
    normalize_set_theme_args, normalize_set_theme_args_with_fallback, render_compact_tools_menu,
    render_compact_tools_menu_for_mode, text_contains_positive_amount_literal, undo_agent_action,
    AgentToolContext, AgentToolProfile, AgentToolState, SessionEntryMode,
    AGENT_LOOP_PROMPT_TOKEN_LIMIT, AGENT_LOOP_SYSTEM_PROMPT, AGENT_TOOLS_SCHEMA_TOKEN_LIMIT,
    AGENT_TOOL_CATALOG, CORE_COMPACT_MENU_TOKEN_LIMIT, CORE_TOOLS_SCHEMA_TOKEN_LIMIT,
    FULL_COMPACT_MENU_TOKEN_LIMIT, SHAPER_PROMPT_TOKEN_BASELINE, SHAPER_SYSTEM_PROMPT,
    THEME_SELECTION_GUIDE,
};
use holm_ir::{contrast_ratio_hex, CustomThemeDesign, ThemeStyle};
use holm_storage::{validate_memory_input, HolmStorage};
use serde_json::{json, Value};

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
    assert_eq!(AGENT_TOOL_CATALOG.len(), 27);

    // Optional client-side web_search tool schema & compact signature token budgets (Design v2 §5.3).
    let web_search_schema = holm_agent_bridge::agent_tools::web_search_tool_schema_json();
    let web_search_val: serde_json::Value =
        serde_json::from_str(&web_search_schema).expect("valid web_search schema JSON");
    let ws_desc = web_search_val["function"]["description"]
        .as_str()
        .expect("web_search description");
    assert!(
        ws_desc.is_ascii() && ws_desc.len() <= 40,
        "web_search description must be <= 40 ASCII chars: {ws_desc}"
    );
    let mut full_with_ws: Vec<serde_json::Value> =
        serde_json::from_str(&agent_tool_schemas_json(AgentToolProfile::Full)).unwrap();
    full_with_ws.push(web_search_val.clone());
    let full_ws_tokens = estimate_tokens(&serde_json::to_string(&full_with_ws).unwrap());
    assert!(
        full_ws_tokens <= AGENT_TOOLS_SCHEMA_TOKEN_LIMIT,
        "Full + web_search schema tokens {full_ws_tokens} > {AGENT_TOOLS_SCHEMA_TOKEN_LIMIT}"
    );

    let mut core_with_ws: Vec<serde_json::Value> =
        serde_json::from_str(&agent_tool_schemas_json(AgentToolProfile::Core)).unwrap();
    core_with_ws.push(web_search_val);
    let core_ws_tokens = estimate_tokens(&serde_json::to_string(&core_with_ws).unwrap());
    assert!(
        core_ws_tokens <= CORE_TOOLS_SCHEMA_TOKEN_LIMIT,
        "Core + web_search schema tokens {core_ws_tokens} > {CORE_TOOLS_SCHEMA_TOKEN_LIMIT}"
    );

    let full_menu_ws = format!(
        "{}\n- {}",
        render_compact_tools_menu(AgentToolProfile::Full),
        holm_agent_bridge::agent_tools::WEB_SEARCH_COMPACT_SIG
    );
    assert!(estimate_tokens(&full_menu_ws) <= FULL_COMPACT_MENU_TOKEN_LIMIT);
    let core_menu_ws = format!(
        "{}\n- {}",
        render_compact_tools_menu(AgentToolProfile::Core),
        holm_agent_bridge::agent_tools::WEB_SEARCH_COMPACT_SIG
    );
    assert!(estimate_tokens(&core_menu_ws) <= CORE_COMPACT_MENU_TOKEN_LIMIT);
}

#[test]
fn memory_key_slug_is_short_and_digit_free() {
    let long_island = "a".repeat(48);
    let slug = format_memory_key_slug(Some(&format!("island:{long_island}")), "偏好紧凑布局");
    assert_eq!(slug.len(), 23);
    assert!(slug.starts_with("i:"));
    assert!(slug.bytes().all(|b| !b.is_ascii_digit()));
    validate_memory_input(&slug, "偏好紧凑布局").unwrap();

    let global_slug = format_memory_key_slug(None, "喜欢原生极简");
    assert_eq!(global_slug.len(), 14);
    assert!(global_slug.starts_with("g:"));
    assert!(global_slug.bytes().all(|b| !b.is_ascii_digit()));
    validate_memory_input(&global_slug, "喜欢原生极简").unwrap();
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

fn seeded_storage() -> HolmStorage {
    let storage = HolmStorage::open_in_memory().expect("open memory storage");
    storage
        .install_deterministic_seed(
            "daily_ledger",
            "极简日常记账",
            include_str!("../../../seeds/daily_ledger.json"),
            "seed",
            1_766_199_970_000,
        )
        .expect("install daily_ledger seed");
    storage
        .install_deterministic_seed(
            "caffeine_tracker",
            "咖啡因雷达",
            include_str!("../../../seeds/caffeine_tracker.json"),
            "seed",
            1_766_199_980_000,
        )
        .expect("install caffeine_tracker seed");
    storage
}

fn ledger_ctx(user_turn_text: Option<&str>) -> AgentToolContext {
    AgentToolContext {
        active_island_id: Some("daily_ledger".to_string()),
        now_ms: 1_766_200_000_000,
        locale: "zh-Hans".to_string(),
        user_turn_text: user_turn_text.map(str::to_string),
        ..Default::default()
    }
}

fn tx_fields(amount: f64, note: &str) -> Value {
    json!({
        "title": "午餐",
        "amount": amount,
        "kind": "expense",
        "category": "餐饮",
        "spent_at": 1_766_200_000_000_i64,
        "note": note
    })
}

#[test]
fn token_budget_ratchet_holds_for_prompts_guides_schemas_and_compact_menus() {
    let shaper_tokens = estimate_tokens(SHAPER_SYSTEM_PROMPT);
    let agent_tokens = estimate_tokens(AGENT_LOOP_SYSTEM_PROMPT);
    let guide_tokens = estimate_tokens(THEME_SELECTION_GUIDE);
    let full_schema_tokens = estimate_tokens(&agent_tool_schemas_json(AgentToolProfile::Full));
    let core_schema_tokens = estimate_tokens(&agent_tool_schemas_json(AgentToolProfile::Core));
    let full_menu_tokens = estimate_tokens(&render_compact_tools_menu(AgentToolProfile::Full));
    let core_menu_tokens = estimate_tokens(&render_compact_tools_menu(AgentToolProfile::Core));
    let web_search_schema = holm_agent_bridge::agent_tools::web_search_tool_schema_json();
    let ws_val: Value = serde_json::from_str(&web_search_schema).unwrap();
    let mut full_ws_schemas: Vec<Value> =
        serde_json::from_str(&agent_tool_schemas_json(AgentToolProfile::Full)).unwrap();
    full_ws_schemas.push(ws_val.clone());
    let full_ws_tokens = estimate_tokens(&serde_json::to_string(&full_ws_schemas).unwrap());
    let mut core_ws_schemas: Vec<Value> =
        serde_json::from_str(&agent_tool_schemas_json(AgentToolProfile::Core)).unwrap();
    core_ws_schemas.push(ws_val);
    let core_ws_tokens = estimate_tokens(&serde_json::to_string(&core_ws_schemas).unwrap());
    let full_menu_ws_tokens = estimate_tokens(&format!(
        "{}\n- {}",
        render_compact_tools_menu(AgentToolProfile::Full),
        holm_agent_bridge::agent_tools::WEB_SEARCH_COMPACT_SIG
    ));
    let core_menu_ws_tokens = estimate_tokens(&format!(
        "{}\n- {}",
        render_compact_tools_menu(AgentToolProfile::Core),
        holm_agent_bridge::agent_tools::WEB_SEARCH_COMPACT_SIG
    ));

    eprintln!(
        "TOKEN_BUDGETS shaper={shaper_tokens} agent={agent_tokens} guide={guide_tokens} full_schema={full_schema_tokens} full_ws_schema={full_ws_tokens} core_schema={core_schema_tokens} core_ws_schema={core_ws_tokens} full_menu={full_menu_tokens} full_menu_ws={full_menu_ws_tokens} core_menu={core_menu_tokens} core_menu_ws={core_menu_ws_tokens}"
    );
    for mode in [
        SessionEntryMode::TalkBar,
        SessionEntryMode::ShapeIsland,
        SessionEntryMode::ShapeNode,
        SessionEntryMode::RecordFocus,
        SessionEntryMode::CreateIsland,
    ] {
        let schema_tokens = estimate_tokens(&agent_tool_schemas_json_for_mode(
            AgentToolProfile::Full,
            mode,
        ));
        let menu_tokens = estimate_tokens(&render_compact_tools_menu_for_mode(
            AgentToolProfile::Full,
            mode,
        ));
        eprintln!("MODE_BUDGETS {mode:?} schema={schema_tokens} menu={menu_tokens}");
        assert!(
            schema_tokens <= AGENT_TOOLS_SCHEMA_TOKEN_LIMIT,
            "{mode:?} schema tokens {schema_tokens} > {AGENT_TOOLS_SCHEMA_TOKEN_LIMIT}"
        );
        assert!(
            menu_tokens <= FULL_COMPACT_MENU_TOKEN_LIMIT,
            "{mode:?} compact menu tokens {menu_tokens} > {FULL_COMPACT_MENU_TOKEN_LIMIT}"
        );
    }
    eprintln!(
        "MODE_BUDGETS_CORE talkbar_schema={} talkbar_menu={} create_schema={} create_menu={}",
        estimate_tokens(&agent_tool_schemas_json_for_mode(
            AgentToolProfile::Core,
            SessionEntryMode::TalkBar
        )),
        estimate_tokens(&render_compact_tools_menu_for_mode(
            AgentToolProfile::Core,
            SessionEntryMode::TalkBar
        )),
        estimate_tokens(&agent_tool_schemas_json_for_mode(
            AgentToolProfile::Core,
            SessionEntryMode::CreateIsland
        )),
        estimate_tokens(&render_compact_tools_menu_for_mode(
            AgentToolProfile::Core,
            SessionEntryMode::CreateIsland
        ))
    );

    assert!(shaper_tokens <= SHAPER_PROMPT_TOKEN_BASELINE);
    assert!(
        agent_tokens <= 900,
        "agent prompt tokens {agent_tokens} > 900"
    );
    assert!(
        guide_tokens <= 600,
        "theme guide tokens {guide_tokens} > 600"
    );
    assert!(full_schema_tokens <= 2_000);
    assert!(full_ws_tokens <= 2_000);
    assert!(core_schema_tokens <= 1_000);
    assert!(core_ws_tokens <= 1_000);
    assert!(full_menu_tokens <= 900);
    assert!(full_menu_ws_tokens <= 900);
    assert!(core_menu_tokens <= 550);
    assert!(core_menu_ws_tokens <= 550);
    assert!(
        get_ir_guide_slice("themes").len() == THEME_SELECTION_GUIDE.len(),
        "themes guide slice must be THEME_SELECTION_GUIDE"
    );
}

#[test]
fn mode_narrowed_tool_schemas_and_menus_respect_entry_contracts() {
    let create_schemas =
        agent_tool_schemas_for_mode(AgentToolProfile::Full, SessionEntryMode::CreateIsland);
    let create_names: Vec<&str> = create_schemas
        .iter()
        .filter_map(|s| s["function"]["name"].as_str())
        .collect();
    assert!(create_names.contains(&"create_island"));
    assert!(create_names.contains(&"get_island_schema"));
    assert!(!create_names.contains(&"add_record"));
    assert!(!create_names.contains(&"delete_record"));
    assert!(!create_names.contains(&"update_record"));

    let create_menu =
        render_compact_tools_menu_for_mode(AgentToolProfile::Full, SessionEntryMode::CreateIsland);
    assert!(create_menu.contains("create_island("));
    assert!(!create_menu.contains("add_record("));
    assert!(!create_menu.contains("delete_record("));

    let focus_schemas =
        agent_tool_schemas_for_mode(AgentToolProfile::Full, SessionEntryMode::RecordFocus);
    let focus_names: Vec<&str> = focus_schemas
        .iter()
        .filter_map(|s| s["function"]["name"].as_str())
        .collect();
    assert!(focus_names.contains(&"update_record"));
    assert!(focus_names.contains(&"delete_record"));
    assert!(!focus_names.contains(&"create_island"));
    assert!(!focus_names.contains(&"set_theme"));

    let node_schemas =
        agent_tool_schemas_for_mode(AgentToolProfile::Full, SessionEntryMode::ShapeNode);
    let node_names: Vec<&str> = node_schemas
        .iter()
        .filter_map(|s| s["function"]["name"].as_str())
        .collect();
    assert!(node_names.contains(&"patch_island") || node_names.contains(&"set_theme"));
    assert!(!node_names.contains(&"create_island"));

    let talk_schemas =
        agent_tool_schemas_for_mode(AgentToolProfile::Full, SessionEntryMode::TalkBar);
    let talk_names: Vec<&str> = talk_schemas
        .iter()
        .filter_map(|s| s["function"]["name"].as_str())
        .collect();
    assert_eq!(talk_names.len(), AGENT_TOOL_CATALOG.len());
}

#[test]
fn amount_literal_detection_accepts_arabic_and_chinese_excludes_classifiers_and_dates() {
    for positive in [
        "午餐 28.5",
        "午餐28.5元",
        "打车三十五块",
        "买咖啡二十八块五",
        "花了¥42",
        "一共一百二十块钱",
        "记账 12.50",
    ] {
        assert!(
            text_contains_positive_amount_literal(positive),
            "expected amount literal in {positive:?}"
        );
    }
    for non_amount in [
        "",
        "abc",
        "刚才吃了顿饭",
        "喝了两杯咖啡",
        "买五个苹果",
        "2026-12-22 12:30 吃了饭",
        "今天 2026/12/22",
        "早餐吃了三顿",
    ] {
        assert!(
            !text_contains_positive_amount_literal(non_amount),
            "did not expect amount literal in {non_amount:?}"
        );
    }
}

#[test]
fn ledger_guardrails_prevent_hallucinated_amounts_but_allow_images_and_text_updates() {
    let storage = seeded_storage();
    let mut state = AgentToolState::new();

    // G04: user did not provide any amount; model guesses -> blocked, zero records written.
    let ctx = ledger_ctx(Some("abc"));
    let blocked = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "add_record",
        &json!({
            "island_id": "daily_ledger",
            "entity": "transaction",
            "fields": tx_fields(25.0, "")
        })
        .to_string(),
    );
    assert!(!blocked.ok);
    assert_eq!(
        blocked.error_code.as_deref(),
        Some("AMOUNT_NOT_PROVIDED_IN_USER_INPUT")
    );
    assert!(blocked.undo_token.is_none());
    let payload: Value = serde_json::from_str(&blocked.payload_json).unwrap();
    assert_eq!(payload["code"], "AMOUNT_NOT_PROVIDED_IN_USER_INPUT");
    assert_eq!(
        storage
            .count_active_records_by_island()
            .unwrap()
            .get("daily_ledger")
            .copied()
            .unwrap_or(0),
        0
    );

    // G05: classifier "一顿" must not be treated as 1 yuan.
    let ctx = ledger_ctx(Some("刚才吃了顿饭"));
    let blocked = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "add_record",
        &json!({
            "island_id": "daily_ledger",
            "entity": "transaction",
            "fields": tx_fields(1.0, "")
        })
        .to_string(),
    );
    assert!(!blocked.ok);
    assert_eq!(
        blocked.error_code.as_deref(),
        Some("AMOUNT_NOT_PROVIDED_IN_USER_INPUT")
    );

    // G01: Arabic amount in user text succeeds with undo token.
    let ctx = ledger_ctx(Some("午餐 28.5"));
    let ok = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "add_record",
        &json!({
            "island_id": "daily_ledger",
            "entity": "transaction",
            "fields": tx_fields(28.5, "")
        })
        .to_string(),
    );
    assert!(ok.ok, "expected ok, got {:?}", ok.payload_json);
    assert!(ok.undo_token.is_some());
    let ok_payload: Value = serde_json::from_str(&ok.payload_json).unwrap();
    let record_id = ok_payload["record_id"].as_str().unwrap().to_string();
    let stored = storage
        .get_record("daily_ledger", "transaction", &record_id)
        .unwrap()
        .expect("record stored");
    assert_eq!(stored.payload["amount"], json!(28.5));

    // G02: Chinese numerals "三十五块" pass guardrail.
    let ctx = ledger_ctx(Some("打车三十五块"));
    let ok = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "add_record",
        &json!({
            "island_id": "daily_ledger",
            "entity": "transaction",
            "fields": tx_fields(35.0, "")
        })
        .to_string(),
    );
    assert!(ok.ok);

    // Image bypass: when the user turn has an attached image, Rule 2 is skipped.
    let mut img_ctx = ledger_ctx(Some("小票见图"));
    img_ctx.user_turn_has_image = true;
    let ok = dispatch_agent_tool(
        &storage,
        &mut state,
        &img_ctx,
        "add_record",
        &json!({
            "island_id": "daily_ledger",
            "entity": "transaction",
            "fields": tx_fields(16.0, "图片记账")
        })
        .to_string(),
    );
    assert!(ok.ok);

    // Invalid amount is always rejected even with valid user text.
    let ctx = ledger_ctx(Some("午餐 38"));
    for bad_amount in [0.0, -5.0] {
        let out = dispatch_agent_tool(
            &storage,
            &mut state,
            &ctx,
            "add_record",
            &json!({
                "island_id": "daily_ledger",
                "entity": "transaction",
                "fields": tx_fields(bad_amount, "")
            })
            .to_string(),
        );
        assert!(!out.ok);
        assert_eq!(out.error_code.as_deref(), Some("INVALID_AMOUNT"));
    }

    // Backward compatibility: None user_turn_text skips Rule 2.
    let ctx = ledger_ctx(None);
    let ok = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "add_record",
        &json!({
            "island_id": "daily_ledger",
            "entity": "transaction",
            "fields": tx_fields(9.0, "")
        })
        .to_string(),
    );
    assert!(ok.ok);

    // G06: update_record changing only note must never be blocked by amount guard.
    let ctx = ledger_ctx(Some("帮我把上一笔的备注改成团队聚餐"));
    let updated = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "update_record",
        &json!({
            "island_id": "daily_ledger",
            "entity": "transaction",
            "record_id": record_id,
            "fields": { "note": "团队聚餐" }
        })
        .to_string(),
    );
    assert!(
        updated.ok,
        "note-only update must pass: {}",
        updated.payload_json
    );
    let after = storage
        .get_record("daily_ledger", "transaction", &record_id)
        .unwrap()
        .unwrap();
    assert_eq!(after.payload["amount"], json!(28.5));
    assert_eq!(after.payload["note"], json!("团队聚餐"));

    // update_record that modifies amount with no user amount is blocked.
    let ctx = ledger_ctx(Some("改一下金额"));
    let blocked_update = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "update_record",
        &json!({
            "island_id": "daily_ledger",
            "entity": "transaction",
            "record_id": record_id,
            "fields": { "amount": 38.0 }
        })
        .to_string(),
    );
    assert!(!blocked_update.ok);
    assert_eq!(
        blocked_update.error_code.as_deref(),
        Some("AMOUNT_NOT_PROVIDED_IN_USER_INPUT")
    );

    // G17: update_record amount with explicit "38" in user text succeeds.
    let ctx = ledger_ctx(Some("金额改成 38"));
    let ok_update = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "update_record",
        &json!({
            "island_id": "daily_ledger",
            "entity": "transaction",
            "record_id": record_id,
            "fields": { "amount": 38.0 }
        })
        .to_string(),
    );
    assert!(ok_update.ok, "{}", ok_update.payload_json);
    let after2 = storage
        .get_record("daily_ledger", "transaction", &record_id)
        .unwrap()
        .unwrap();
    assert_eq!(after2.payload["amount"], json!(38.0));
}

#[test]
fn custom_theme_normalization_heals_wcag_aliases_bounds_and_eink_mono() {
    let patch = normalize_set_theme_args(&json!({
        "style": "washi_journal",
        "typography": "serif",
        "custom": {
            "name": "京都抹茶手账风",
            "appearance": "light",
            "canvas_bg": "#F6F1E3",
            "card_bg": "#FFFBF0",
            "ink_primary": "#2B2A1F",
            "ink_secondary": "#5A5740",
            "accent": "#B23A2B",
            "accent_fg": "#FFFFFF",
            "accent_secondary": "#4F6F3A",
            "border_color": "#D8CDB0",
            "card_radius": 99,
            "border_width": 8,
            "shadow_style": "soft",
            "surface_pattern": "paper_grain"
        }
    }))
    .unwrap();
    assert_eq!(patch.get("style"), Some(&json!("washi_journal")));
    assert_eq!(patch.get("typography"), Some(&json!("serif")));
    let custom_json = patch.get("custom_design").expect("custom_design present");
    let design: CustomThemeDesign = serde_json::from_value(custom_json.clone()).unwrap();
    assert_eq!(design.custom_theme_name.as_deref(), Some("京都抹茶手账风"));
    assert_eq!(design.card_radius, Some(24), "radius must clamp to 0..=24");
    assert_eq!(design.border_width, Some(3), "border must clamp to 0..=3");
    assert_eq!(design.shadow_style.as_deref(), Some("soft"));
    assert_eq!(design.surface_pattern.as_deref(), Some("paper_grain"));

    // G32: low-contrast colors are deterministically healed to WCAG AA >= 4.5:1.
    let low = normalize_set_theme_args(&json!({
        "style": "washi_journal",
        "custom": {
            "canvas_bg": "#F6F1E3",
            "card_bg": "#FFFBF0",
            "ink_primary": "#F0EAD8",
            "ink_secondary": "#F5EFE0",
            "accent": "#EFE6C9",
            "accent_fg": "#F8F3E6"
        }
    }))
    .unwrap();
    let healed: CustomThemeDesign =
        serde_json::from_value(low.get("custom_design").unwrap().clone()).unwrap();
    for (fg, bg, label) in [
        (
            healed.ink_primary.as_deref().unwrap(),
            healed.canvas_bg.as_deref().unwrap(),
            "ink_primary/canvas_bg",
        ),
        (
            healed.ink_primary.as_deref().unwrap(),
            healed.card_bg.as_deref().unwrap(),
            "ink_primary/card_bg",
        ),
        (
            healed.ink_secondary.as_deref().unwrap(),
            healed.card_bg.as_deref().unwrap(),
            "ink_secondary/card_bg",
        ),
        (
            healed.ink_secondary.as_deref().unwrap(),
            healed.canvas_bg.as_deref().unwrap(),
            "ink_secondary/canvas_bg",
        ),
        (
            healed.accent_fg.as_deref().unwrap(),
            healed.accent.as_deref().unwrap(),
            "accent_fg/accent",
        ),
    ] {
        let ratio = contrast_ratio_hex(fg, bg).unwrap();
        assert!(
            ratio >= 4.5,
            "{label} healed contrast {ratio:.2} < 4.5 ({fg} on {bg})"
        );
    }

    // Top-level custom fields + hex accent routing through with_fallback.
    let with_fallback = normalize_set_theme_args_with_fallback(
        &json!({
            "name": "苔绿手账",
            "canvas_bg": "#F1F3E9",
            "card_bg": "#FAFBF4",
            "ink_primary": "#22261A",
            "accent": "#5C7A3E",
            "accent_fg": "#FFFFFF",
            "card_radius": 12,
            "border_width": 1
        }),
        ThemeStyle::WashiJournal,
    )
    .unwrap();
    assert_eq!(
        with_fallback.get("style"),
        Some(&json!("washi_journal")),
        "fallback style inherited"
    );
    let design2: CustomThemeDesign =
        serde_json::from_value(with_fallback.get("custom_design").unwrap().clone()).unwrap();
    assert_eq!(design2.custom_theme_name.as_deref(), Some("苔绿手账"));
    assert_eq!(design2.accent.as_deref(), Some("#5C7A3E"));
    assert!(
        with_fallback.get("accent").is_none(),
        "hex accent must not enter curated accent field"
    );

    // EinkMono strips chromatic custom fields while preserving structure/name.
    let mono = normalize_set_theme_args(&json!({
        "style": "eink_mono",
        "custom": {
            "name": "纸墨定制",
            "canvas_bg": "#FFFFFF",
            "card_bg": "#F5F5F5",
            "ink_primary": "#000000",
            "accent": "#FF0000",
            "accent_fg": "#FFFF00",
            "accent_secondary": "#00FF00",
            "card_radius": 8,
            "border_width": 2
        }
    }))
    .unwrap();
    let mono_json = mono.get("custom_design").unwrap();
    assert!(mono_json.get("accent").is_none());
    assert!(mono_json.get("accent_fg").is_none());
    assert!(mono_json.get("accent_secondary").is_none());
    assert_eq!(mono_json.get("custom_theme_name"), Some(&json!("纸墨定制")));
    assert_eq!(mono_json.get("card_radius"), Some(&json!(8)));

    // Design §2.8.2: omitting `style` inherits the baseline (`native` for the standalone helper).
    let inherited = normalize_set_theme_args(&json!({ "island_id": "x" })).unwrap();
    assert_eq!(inherited.get("style"), Some(&json!("native")));
    let inherited_fallback = normalize_set_theme_args_with_fallback(
        &json!({ "island_id": "x" }),
        ThemeStyle::WashiJournal,
    )
    .unwrap();
    assert_eq!(
        inherited_fallback.get("style"),
        Some(&json!("washi_journal")),
        "missing style inherits current island style"
    );
}

#[test]
fn preview_change_lines_are_human_readable_and_report_preserved_records() {
    let storage = seeded_storage();
    let mut state = AgentToolState::new();
    let ctx = ledger_ctx(Some("午餐 28.5"));
    for amount in [28.5, 12.0] {
        let out = dispatch_agent_tool(
            &storage,
            &mut state,
            &ledger_ctx(Some(&format!("午餐 {amount}"))),
            "add_record",
            &json!({
                "island_id": "daily_ledger",
                "entity": "transaction",
                "fields": tx_fields(amount, "")
            })
            .to_string(),
        );
        assert!(out.ok);
    }

    let preview = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "set_theme",
        &json!({
            "island_id": "daily_ledger",
            "style": "washi_journal",
            "custom": { "name": "京都抹茶手账风", "canvas_bg": "#F6F1E3", "card_bg": "#FFFBF0", "ink_primary": "#2B2A1F", "accent": "#B23A2B", "accent_fg": "#FFFFFF" }
        })
        .to_string(),
    );
    assert!(preview.ok, "{}", preview.payload_json);
    assert!(preview.preview_id.is_some());
    let payload: Value = serde_json::from_str(&preview.payload_json).unwrap();
    assert_eq!(payload["scope"], "theme");
    assert_eq!(payload["summary"], "应用定制主题「京都抹茶手账风」");
    assert_eq!(payload["preserved_record_count"], 2);
    let lines = payload["change_lines"]
        .as_array()
        .expect("change_lines array");
    assert!(!lines.is_empty());
    for line in lines {
        let text = line.as_str().unwrap();
        for forbidden in [
            "PatchOp",
            "ui.insert_node",
            "ui.update_node",
            "schema_rev",
            "ViewNode",
            "IslandIr",
        ] {
            assert!(
                !text.contains(forbidden),
                "change line contains engineering jargon {forbidden}: {text}"
            );
        }
    }
    // Preview does not mutate the stored theme until the user applies it.
    let head = storage.get_head_revision("daily_ledger").unwrap();
    let head_ir: holm_ir::IslandIr = serde_json::from_str(&head.ir_json).unwrap();
    assert_eq!(
        head_ir.theme.as_ref().map(|t| t.style),
        Some(ThemeStyle::Native)
    );
}
