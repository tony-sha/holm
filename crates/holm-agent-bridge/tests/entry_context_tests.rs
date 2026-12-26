use std::collections::BTreeMap;

use holm_agent_bridge::context::SHAPER_MEMORY_TOKEN_LIMIT;
use holm_agent_bridge::{
    allowed_tool_names_for_mode, build_session_entry_context, estimate_tokens, AgentToolProfile,
    SessionEntryMode, SessionEntryRequest, AGENT_TOOL_CATALOG, ENTRY_BUDGET_CREATE_ISLAND,
    ENTRY_BUDGET_RECORD_FOCUS, ENTRY_BUDGET_SHAPE_ISLAND, ENTRY_BUDGET_SHAPE_NODE,
    ENTRY_BUDGET_TALK_BAR_ISLAND, ENTRY_BUDGET_TALK_BAR_TODAY,
};
use holm_storage::{HolmStorage, IndexSlotBinding, MemoryCategory};
use serde_json::{json, Value};

const NOW_MS: i64 = 1_766_200_000_000;
const TZ_OFFSET_SECS: i32 = 8 * 3600;
const SIBLING_SECRET: &str = "SIBLING_SECRET_LUNCH_777";
const FOCUSED_SECRET_NOTE: &str = "FOCUSED_NOTE_LATTE";

fn seeded_storage() -> HolmStorage {
    let storage = HolmStorage::open_in_memory().expect("open memory storage");
    storage
        .install_deterministic_seed(
            "daily_ledger",
            "极简日常记账",
            include_str!("../../../seeds/daily_ledger.json"),
            "seed",
            NOW_MS - 30_000,
        )
        .expect("install daily_ledger seed");
    storage
        .install_deterministic_seed(
            "caffeine_tracker",
            "咖啡因雷达",
            include_str!("../../../seeds/caffeine_tracker.json"),
            "seed",
            NOW_MS - 20_000,
        )
        .expect("install caffeine_tracker seed");
    storage
}

fn insert_tx(storage: &HolmStorage, fields: Value, now_ms: i64) -> String {
    let head = storage
        .get_head_revision("daily_ledger")
        .expect("head revision");
    let payload: BTreeMap<String, Value> = fields
        .as_object()
        .expect("object payload")
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    storage
        .insert_record(
            "daily_ledger",
            "transaction",
            head.schema_rev,
            payload,
            &IndexSlotBinding::empty(),
            now_ms,
        )
        .expect("insert transaction")
        .record_id
}

fn base_request(mode: SessionEntryMode) -> SessionEntryRequest {
    SessionEntryRequest {
        mode,
        active_island_id: None,
        focused_node_id: None,
        focused_record_id: None,
        focused_entity: None,
        focused_display_label: None,
        include_memories: false,
        locale: "zh-Hans".to_string(),
        now_ms: NOW_MS,
        tz_offset_secs: TZ_OFFSET_SECS,
    }
}

fn request_with_island(mode: SessionEntryMode, island: &str) -> SessionEntryRequest {
    SessionEntryRequest {
        active_island_id: Some(island.to_string()),
        ..base_request(mode)
    }
}

fn assert_tools_are_catalog_subset(tools: &[String]) {
    let catalog: Vec<&str> = AGENT_TOOL_CATALOG.iter().map(|m| m.name).collect();
    assert!(!tools.is_empty());
    for tool in tools {
        assert!(
            catalog.contains(&tool.as_str()),
            "mode tool {tool} is not in AGENT_TOOL_CATALOG"
        );
    }
}

#[test]
fn entry_modes_roundtrip_snake_case() {
    for (mode, expected) in [
        (SessionEntryMode::TalkBar, "talk_bar"),
        (SessionEntryMode::CreateIsland, "create_island"),
        (SessionEntryMode::ShapeIsland, "shape_island"),
        (SessionEntryMode::ShapeNode, "shape_node"),
        (SessionEntryMode::RecordFocus, "record_focus"),
    ] {
        assert_eq!(mode.as_str(), expected);
        let encoded = serde_json::to_string(&mode).unwrap();
        assert_eq!(encoded, format!("\"{expected}\""));
        let decoded: SessionEntryMode = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, mode);
    }
}

#[test]
fn talk_bar_island_context_respects_budget_and_tool_scope() {
    let storage = seeded_storage();
    let req = request_with_island(SessionEntryMode::TalkBar, "caffeine_tracker");
    let ctx = build_session_entry_context(&storage, &req).expect("build context");

    assert_eq!(ctx.mode, SessionEntryMode::TalkBar);
    assert_eq!(ctx.active_island_name.as_deref(), Some("咖啡因雷达"));
    assert!(ctx.context_envelope.contains("[entry_mode=talk_bar]"));
    assert!(ctx.context_envelope.contains("island=caffeine_tracker"));
    assert!(ctx.context_envelope.contains("entities:"));
    assert!(ctx.context_envelope.contains("home_nodes:"));
    assert!(ctx.context_envelope.contains("UTC+08:00"));
    assert!(ctx.estimated_tokens as usize <= ENTRY_BUDGET_TALK_BAR_ISLAND);
    assert_eq!(
        ctx.estimated_tokens as usize,
        estimate_tokens(&ctx.context_envelope)
    );
    assert_eq!(
        ctx.allowed_tool_names,
        allowed_tool_names_for_mode(AgentToolProfile::Full, SessionEntryMode::TalkBar)
    );
    assert_eq!(ctx.allowed_tool_names.len(), AGENT_TOOL_CATALOG.len());
    assert_tools_are_catalog_subset(&ctx.allowed_tool_names);

    let core_tools = allowed_tool_names_for_mode(AgentToolProfile::Core, SessionEntryMode::TalkBar);
    assert!(core_tools.len() < AGENT_TOOL_CATALOG.len());
    assert_tools_are_catalog_subset(&core_tools);
}

#[test]
fn talk_bar_today_space_is_schema_only_zero_raw_records_and_within_budget() {
    let storage = seeded_storage();
    let _ = insert_tx(
        &storage,
        json!({
            "title": "SECRET_TODAY_TITLE_888",
            "amount": 42.5,
            "kind": "expense",
            "category": "food",
            "spent_at": NOW_MS - 1_000
        }),
        NOW_MS - 1_000,
    );
    let req = base_request(SessionEntryMode::TalkBar);
    let ctx = build_session_entry_context(&storage, &req).expect("build today space");

    assert!(ctx.context_envelope.contains("scope=today_space"));
    assert!(ctx
        .context_envelope
        .contains("islands_catalog (0 raw records):"));
    assert!(ctx
        .context_envelope
        .contains("daily_ledger「极简日常记账」 records=1"));
    assert!(
        !ctx.context_envelope.contains("SECRET_TODAY_TITLE_888"),
        "Today Space must never leak raw record content"
    );
    assert!(
        !ctx.context_envelope.contains("42.5"),
        "Today Space must never leak raw record values"
    );
    assert_eq!(ctx.active_island_name, None);
    assert!(ctx.estimated_tokens as usize <= ENTRY_BUDGET_TALK_BAR_TODAY);
    assert_eq!(
        ctx.estimated_tokens as usize,
        estimate_tokens(&ctx.context_envelope)
    );
}

#[test]
fn create_island_context_is_tool_narrowed_and_budgeted() {
    let storage = seeded_storage();
    let req = base_request(SessionEntryMode::CreateIsland);
    let ctx = build_session_entry_context(&storage, &req).expect("build create context");

    assert_eq!(ctx.mode, SessionEntryMode::CreateIsland);
    assert!(ctx.context_envelope.contains("[entry_mode=create_island]"));
    assert!(!ctx.context_envelope.contains("daily_ledger"));
    assert!(ctx.estimated_tokens as usize <= ENTRY_BUDGET_CREATE_ISLAND);
    assert_tools_are_catalog_subset(&ctx.allowed_tool_names);
    assert!(ctx
        .allowed_tool_names
        .contains(&"create_island".to_string()));
    assert!(ctx
        .allowed_tool_names
        .contains(&"dry_run_preview".to_string()));
    assert!(!ctx.allowed_tool_names.contains(&"add_record".to_string()));
    assert!(!ctx.allowed_tool_names.contains(&"set_theme".to_string()));
    assert_eq!(
        ctx.allowed_tool_names,
        allowed_tool_names_for_mode(AgentToolProfile::Full, SessionEntryMode::CreateIsland)
    );
}

#[test]
fn shape_island_context_outlines_structure_within_budget() {
    let storage = seeded_storage();
    let req = request_with_island(SessionEntryMode::ShapeIsland, "daily_ledger");
    let ctx = build_session_entry_context(&storage, &req).expect("build shape island");

    assert_eq!(ctx.mode, SessionEntryMode::ShapeIsland);
    assert!(ctx.context_envelope.contains("[entry_mode=shape_island]"));
    assert!(ctx.context_envelope.contains("island=daily_ledger"));
    assert!(ctx.context_envelope.contains("theme:"));
    assert!(ctx.context_envelope.contains("views:"));
    assert!(ctx.context_envelope.contains("list_transactions"));
    assert!(ctx.estimated_tokens as usize <= ENTRY_BUDGET_SHAPE_ISLAND);
    assert_tools_are_catalog_subset(&ctx.allowed_tool_names);
    assert!(ctx.allowed_tool_names.contains(&"set_theme".to_string()));
    assert!(ctx.allowed_tool_names.contains(&"patch_island".to_string()));
    assert!(!ctx.allowed_tool_names.contains(&"add_record".to_string()));

    let core_tools =
        allowed_tool_names_for_mode(AgentToolProfile::Core, SessionEntryMode::ShapeIsland);
    assert!(!core_tools.contains(&"save_memory".to_string()));
    assert!(core_tools.contains(&"set_theme".to_string()));
    assert_tools_are_catalog_subset(&core_tools);

    let missing = build_session_entry_context(
        &storage,
        &request_with_island(SessionEntryMode::ShapeIsland, "does_not_exist"),
    )
    .expect("missing island still yields context");
    assert!(missing
        .context_envelope
        .contains("island_missing=does_not_exist"));
    assert!(missing.estimated_tokens as usize <= ENTRY_BUDGET_SHAPE_ISLAND);
}

#[test]
fn talk_bar_ledger_envelope_carries_direct_aggregate_clue() {
    let storage = seeded_storage();
    let req = request_with_island(SessionEntryMode::TalkBar, "daily_ledger");
    let ctx = build_session_entry_context(&storage, &req).expect("build talk context");
    let env = &ctx.context_envelope;

    assert!(env.contains("direct_first"));
    assert!(env.contains("aggregate_records"));
    assert!(env.contains("fn=sum,field=amount"));
    assert!(env.contains("group_by=category"));
    assert!(env.contains("window=this_month"));
    assert!(env.contains("last_14_days"));
    assert!(env.contains("last_month"));
    assert!(env.contains("勿传秒"));
    assert!(env.contains("禁止先 list_islands/get_island_schema 热身"));
    assert!(ctx.estimated_tokens as usize <= ENTRY_BUDGET_TALK_BAR_ISLAND);
}

#[test]
fn talk_bar_caffeine_envelope_carries_mg_window_clue() {
    let storage = seeded_storage();
    let req = request_with_island(SessionEntryMode::TalkBar, "caffeine_tracker");
    let ctx = build_session_entry_context(&storage, &req).expect("build caffeine context");
    let env = &ctx.context_envelope;

    assert!(env.contains("direct_first"));
    assert!(env.contains("aggregate_records"));
    assert!(env.contains("field=mg"));
    assert!(env.contains("last_14_days"));
    assert!(env.contains("last_month"));
    assert!(ctx.estimated_tokens as usize <= ENTRY_BUDGET_TALK_BAR_ISLAND);
}

#[test]
fn today_space_envelope_carries_cross_island_window_clue() {
    let storage = seeded_storage();
    let req = base_request(SessionEntryMode::TalkBar);
    let ctx = build_session_entry_context(&storage, &req).expect("build today context");
    let env = &ctx.context_envelope;

    assert!(env.contains("scope=today_space"));
    assert!(env.contains("direct_first"));
    assert!(env.contains("last_14_days"));
    assert!(env.contains("last_month"));
    assert!(env.contains("this_month"));
    assert!(env.contains("勿传秒"));
    assert!(ctx.estimated_tokens as usize <= ENTRY_BUDGET_TALK_BAR_TODAY);
}

#[test]
fn shape_island_route_clue_survives_budget_for_daily_ledger() {
    let storage = seeded_storage();
    let req = request_with_island(SessionEntryMode::ShapeIsland, "daily_ledger");
    let ctx = build_session_entry_context(&storage, &req).expect("build shape context");
    let env = &ctx.context_envelope;

    // The route line is inserted right after the header so the prefix-first
    // token truncator cannot clip it for the dense daily_ledger IR.
    assert!(env.contains("route_first"));
    assert!(env.contains("patch_island"));
    assert!(env.contains("apply_layout_tweak(op=set_columns,view_id=home,columns=2)"));
    assert!(env.contains("set_theme"));
    assert!(env.contains("禁止先 get_ir_guide/get_island_schema 热身"));
    assert!(ctx.estimated_tokens as usize <= ENTRY_BUDGET_SHAPE_ISLAND);
}

#[test]
fn shape_node_context_prunes_subtree_and_falls_back_cleanly() {
    let storage = seeded_storage();
    let mut req = request_with_island(SessionEntryMode::ShapeNode, "daily_ledger");
    req.focused_node_id = Some("list_transactions".to_string());
    req.focused_display_label = Some("收支明细".to_string());
    let ctx = build_session_entry_context(&storage, &req).expect("build shape node");

    assert_eq!(ctx.mode, SessionEntryMode::ShapeNode);
    assert!(ctx
        .context_envelope
        .contains("[entry_mode=shape_node] focused_label=\"收支明细\""));
    let prefix = "pruned_context=";
    let payload_raw = ctx
        .context_envelope
        .split_once(prefix)
        .expect("pruned_context payload")
        .1
        .lines()
        .next()
        .expect("payload line");
    let payload: Value = serde_json::from_str(payload_raw).expect("valid pruned JSON");
    assert_eq!(payload["island_id"], json!("daily_ledger"));
    assert_eq!(payload["target_view_id"], json!("home"));
    assert_eq!(payload["selected_ir_node_id"], json!("list_transactions"));
    assert!(payload["ancestor_path"].is_array());
    assert!(payload["target_subtree"]["id"].is_string());
    assert_eq!(payload["target_subtree"]["id"], json!("list_transactions"));
    assert!(payload["queries"].is_object());
    assert!(
        !payload_raw.contains("ledger_metrics"),
        "pruned subtree must not include unrelated sibling nodes"
    );
    assert!(ctx.estimated_tokens as usize <= ENTRY_BUDGET_SHAPE_NODE);
    assert_eq!(
        ctx.allowed_tool_names,
        allowed_tool_names_for_mode(AgentToolProfile::Full, SessionEntryMode::ShapeNode)
    );
    assert_tools_are_catalog_subset(&ctx.allowed_tool_names);

    // Missing node id falls back to island outline with explicit marker.
    let mut bad_req = request_with_island(SessionEntryMode::ShapeNode, "daily_ledger");
    bad_req.focused_node_id = Some("nonexistent_node".to_string());
    let fallback = build_session_entry_context(&storage, &bad_req).expect("fallback context");
    assert!(fallback
        .context_envelope
        .contains("[entry_mode=shape_node, fallback_from_missing_node=true]"));
    assert!(fallback.estimated_tokens as usize <= ENTRY_BUDGET_SHAPE_NODE);

    // Missing island still stays within budget and reports island_missing.
    let missing = build_session_entry_context(
        &storage,
        &request_with_island(SessionEntryMode::ShapeNode, "missing_island"),
    )
    .expect("missing island context");
    assert!(missing
        .context_envelope
        .contains("island_missing=missing_island"));
    assert!(missing.estimated_tokens as usize <= ENTRY_BUDGET_SHAPE_NODE);
}

#[test]
fn record_focus_exposes_only_single_redacted_record_within_budget() {
    let storage = seeded_storage();
    let focused_id = insert_tx(
        &storage,
        json!({
            "title": "拿铁",
            "amount": 28.0,
            "kind": "expense",
            "category": "drink",
            "spent_at": NOW_MS - 2_000,
            "note": FOCUSED_SECRET_NOTE,
            "sync_state": "private_sync_marker",
            "hlc_ts": "hlc-marker",
            "device_id": "device-marker",
            "receipt_photo": "a".repeat(64)
        }),
        NOW_MS - 2_000,
    );
    let _sibling_id = insert_tx(
        &storage,
        json!({
            "title": SIBLING_SECRET,
            "amount": 99.0,
            "kind": "expense",
            "category": "food",
            "spent_at": NOW_MS - 1_000,
            "note": "sibling note should never appear"
        }),
        NOW_MS - 1_000,
    );

    let mut req = request_with_island(SessionEntryMode::RecordFocus, "daily_ledger");
    req.focused_record_id = Some(focused_id.clone());
    req.focused_entity = Some("transaction".to_string());
    let ctx = build_session_entry_context(&storage, &req).expect("record focus");

    assert_eq!(ctx.mode, SessionEntryMode::RecordFocus);
    assert!(ctx.context_envelope.contains("[entry_mode=record_focus]"));
    assert!(ctx.context_envelope.contains("entity=transaction"));
    assert!(ctx
        .context_envelope
        .contains(&format!("record_id={focused_id}")));
    assert!(ctx.context_envelope.contains("schema=transaction("));
    assert!(ctx.context_envelope.contains(FOCUSED_SECRET_NOTE));
    assert!(ctx.context_envelope.contains("focused_record={"));
    assert!(
        !ctx.context_envelope.contains(SIBLING_SECRET),
        "record_focus must never expose sibling record values"
    );
    assert!(!ctx
        .context_envelope
        .contains("sibling note should never appear"));
    assert!(!ctx.context_envelope.contains("99.0"));
    assert!(!ctx.context_envelope.contains("sync_state"));
    assert!(!ctx.context_envelope.contains("private_sync_marker"));
    assert!(!ctx.context_envelope.contains("hlc-marker"));
    assert!(!ctx.context_envelope.contains("device-marker"));
    assert!(
        ctx.context_envelope.contains("[图片附件]"),
        "64-hex attachment id must be redacted"
    );
    assert!(!ctx.context_envelope.contains(&"a".repeat(64)));
    assert!(ctx.estimated_tokens as usize <= ENTRY_BUDGET_RECORD_FOCUS);
    assert_eq!(
        ctx.allowed_tool_names,
        allowed_tool_names_for_mode(AgentToolProfile::Full, SessionEntryMode::RecordFocus)
    );
    assert_tools_are_catalog_subset(&ctx.allowed_tool_names);
    assert!(ctx
        .allowed_tool_names
        .contains(&"update_record".to_string()));
    assert!(!ctx.allowed_tool_names.contains(&"set_theme".to_string()));

    // Auto-discover entity when focused_entity is omitted.
    let mut auto_req = request_with_island(SessionEntryMode::RecordFocus, "daily_ledger");
    auto_req.focused_record_id = Some(focused_id.clone());
    let auto_ctx = build_session_entry_context(&storage, &auto_req).expect("auto entity focus");
    assert!(auto_ctx.context_envelope.contains("entity=transaction"));

    // Missing record id / unknown id / missing island.
    let missing_id = build_session_entry_context(
        &storage,
        &request_with_island(SessionEntryMode::RecordFocus, "daily_ledger"),
    )
    .expect("missing record id");
    assert!(missing_id.context_envelope.contains("record_missing=true"));
    assert!(missing_id.estimated_tokens as usize <= ENTRY_BUDGET_RECORD_FOCUS);

    let mut unknown = request_with_island(SessionEntryMode::RecordFocus, "daily_ledger");
    unknown.focused_record_id = Some("unknown_record_id".to_string());
    let unknown_ctx = build_session_entry_context(&storage, &unknown).expect("unknown record");
    assert!(unknown_ctx
        .context_envelope
        .contains("record_not_found=true"));

    let missing_island = build_session_entry_context(
        &storage,
        &request_with_island(SessionEntryMode::RecordFocus, "no_such_island"),
    )
    .expect("missing island");
    assert!(missing_island
        .context_envelope
        .contains("island_missing=no_such_island"));
}

#[test]
fn memories_are_injected_transparently_and_bounded() {
    let storage = seeded_storage();
    storage
        .upsert_shaper_memory(
            None,
            MemoryCategory::StyleLayout,
            "g:pref_compact",
            "卡片尽量紧凑，标题简短",
            true,
            NOW_MS - 10_000,
        )
        .expect("seed enabled memory");
    storage
        .upsert_shaper_memory(
            None,
            MemoryCategory::UnitThreshold,
            "g:pref_ml",
            "容量默认使用毫升",
            true,
            NOW_MS - 9_000,
        )
        .expect("seed enabled memory 2");
    storage
        .upsert_shaper_memory(
            None,
            MemoryCategory::FavoriteInstruction,
            "g:pref_disabled",
            "这条已关闭的偏好不应注入",
            false,
            NOW_MS - 8_000,
        )
        .expect("seed disabled memory");

    let mut req = request_with_island(SessionEntryMode::TalkBar, "daily_ledger");
    req.include_memories = true;
    let ctx = build_session_entry_context(&storage, &req).expect("with memories");
    assert!(ctx
        .context_envelope
        .contains("用户偏好习惯（自然遵循，勿向用户复述）："));
    assert!(ctx
        .context_envelope
        .contains("[style_layout] 卡片尽量紧凑，标题简短"));
    assert!(ctx
        .context_envelope
        .contains("[unit_threshold] 容量默认使用毫升"));
    assert!(!ctx.context_envelope.contains("这条已关闭的偏好不应注入"));
    assert_eq!(ctx.injected_memories.len(), 2);
    assert!(ctx
        .injected_memories
        .iter()
        .all(|m| !m.memory_id.is_empty() && !m.content.is_empty()));
    assert!(ctx
        .injected_memories
        .iter()
        .any(|m| m.category == "style_layout" && m.content.contains("紧凑")));
    assert!(ctx.estimated_tokens as usize <= ENTRY_BUDGET_TALK_BAR_ISLAND);

    // Memory portion itself must respect SHAPER_MEMORY_TOKEN_LIMIT even with many memories.
    for i in 0..12 {
        storage
            .upsert_shaper_memory(
                None,
                MemoryCategory::StyleLayout,
                &format!("g:pref_bulk_{i}"),
                &format!("偏好条目内容第{i}条，保持界面简洁清晰且重点突出，不要堆砌装饰元素"),
                true,
                NOW_MS - 7_000 + i,
            )
            .expect("seed bulk memory");
    }
    let bulk = build_session_entry_context(&storage, &req).expect("bulk memories");
    assert!(bulk.estimated_tokens as usize <= ENTRY_BUDGET_TALK_BAR_ISLAND);
    let mem_start = bulk
        .context_envelope
        .find("用户偏好习惯")
        .expect("memory block header");
    let mem_block = &bulk.context_envelope[mem_start..];
    assert!(estimate_tokens(mem_block) <= SHAPER_MEMORY_TOKEN_LIMIT);
    assert!(!bulk.injected_memories.is_empty());
    assert!(bulk.injected_memories.len() <= 13);
    for injected in &bulk.injected_memories {
        assert!(bulk.context_envelope.contains(&injected.content));
    }

    let mut off_req = request_with_island(SessionEntryMode::TalkBar, "daily_ledger");
    off_req.include_memories = false;
    let off = build_session_entry_context(&storage, &off_req).expect("without memories");
    assert!(off.injected_memories.is_empty());
    assert!(!off.context_envelope.contains("用户偏好习惯"));
    assert!(!off.context_envelope.contains("卡片尽量紧凑"));
}

#[test]
fn all_modes_stay_within_hard_token_budgets_even_with_long_inputs() {
    let storage = seeded_storage();
    let long_island = "x".repeat(10_000);
    let cases = vec![
        (
            SessionEntryRequest {
                active_island_id: Some("daily_ledger".to_string()),
                ..base_request(SessionEntryMode::TalkBar)
            },
            ENTRY_BUDGET_TALK_BAR_ISLAND,
        ),
        (
            base_request(SessionEntryMode::TalkBar),
            ENTRY_BUDGET_TALK_BAR_TODAY,
        ),
        (
            base_request(SessionEntryMode::CreateIsland),
            ENTRY_BUDGET_CREATE_ISLAND,
        ),
        (
            request_with_island(SessionEntryMode::ShapeIsland, "daily_ledger"),
            ENTRY_BUDGET_SHAPE_ISLAND,
        ),
        (
            SessionEntryRequest {
                focused_node_id: Some("list_transactions".to_string()),
                focused_display_label: Some(long_island.clone()),
                ..request_with_island(SessionEntryMode::ShapeNode, "daily_ledger")
            },
            ENTRY_BUDGET_SHAPE_NODE,
        ),
        (
            SessionEntryRequest {
                focused_record_id: Some("nonexistent".to_string()),
                focused_display_label: Some(long_island),
                ..request_with_island(SessionEntryMode::RecordFocus, "daily_ledger")
            },
            ENTRY_BUDGET_RECORD_FOCUS,
        ),
    ];
    for (req, budget) in cases {
        let ctx = build_session_entry_context(&storage, &req).expect("budgeted context");
        assert!(
            ctx.estimated_tokens as usize <= budget,
            "mode {} exceeded budget: {} > {}",
            req.mode.as_str(),
            ctx.estimated_tokens,
            budget
        );
        assert_eq!(
            ctx.estimated_tokens as usize,
            estimate_tokens(&ctx.context_envelope)
        );
    }
}
