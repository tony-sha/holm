//! v0.5.0 HolmAgentCore Rust zero-mock real-engine E2E test suite (WS-5).
//!
//! Exercises the real `holm-agent-bridge`, `holm-runtime`, `holm-storage`, `holm-validator`,
//! and `holm-ir` crates against real SQLite v7 databases (in-memory & file-backed temp dirs).
//! Strictly zero mocks and zero network dependencies.
//!
//! Note on scope boundaries (Design v3 §7.2 WS-5):
//! - `crates/holm-agent-bridge/Cargo.toml` stays untouched (no `holm-html` / `holm-ffi` dep).
//!   Proposal-level `export_html` / `sync_markdown` guards and `holm-runtime::markdown_interop`
//!   traversal/symlink/unrelated-note protections are exercised directly here; root-whitelist
//!   canonical containment for `confirm_agent_export_html` / `confirm_agent_sync_markdown`
//!   lives in `crates/holm-ffi/src/agent.rs` and is covered by `crates/holm-ffi/tests/agent_ffi_tests.rs`.
//! - Legacy v4/v5/v6 -> v7 DDL migration and `open_read_only` on v6 DBs are covered in
//!   `crates/holm-storage/tests/migration_v7_tests.rs`.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

use holm_agent_bridge::{
    agent_tool_schemas, agent_tool_schemas_json, build_smart_form_prompt_context,
    dispatch_agent_tool, estimate_tokens, extract_smart_form_offline, format_memory_key_slug,
    render_compact_tools_menu, undo_agent_action, validate_and_merge_smart_form_fill,
    AgentPendingItem, AgentToolContext, AgentToolProfile, AgentToolSideEffect, AgentToolState,
    AgentUndoEntry, SmartFormFieldSource, SmartFormMode, AGENT_LOOP_PROMPT_TOKEN_LIMIT,
    AGENT_LOOP_SYSTEM_PROMPT, AGENT_TOOLS_SCHEMA_TOKEN_LIMIT, AGENT_TOOL_CATALOG,
    CORE_COMPACT_MENU_TOKEN_LIMIT, CORE_TOOLS_SCHEMA_TOKEN_LIMIT, FULL_COMPACT_MENU_TOKEN_LIMIT,
    SHAPER_PROMPT_TOKEN_BASELINE, SHAPER_SYSTEM_PROMPT, SMART_FORM_MEMORY_TOKEN_LIMIT,
};
use holm_ir::{
    apply_patch_bundle, diff_ir, ChangeScope, EntitySpec, FieldSpec, FieldType, IslandIr,
    PatchBundle, PatchOp, ThemeBanner, ThemePackModePalette, ThemePackPalette, ThemeStyle,
    ThemeTypography,
};
use holm_runtime::markdown_interop::{
    export_records_to_markdown_folder, sync_markdown_folder, MarkdownConflictPolicy, MarkdownError,
    SyncRecordData,
};
use holm_runtime::reminders::{compute_reminder_schedule, AGENT_REMINDER_IDENTIFIER_PREFIX};
use holm_runtime::{build_resolved_arena, ir_entity_binding, EvalClock};
use holm_storage::{
    validate_memory_input, BatchMutationOp, HolmStorage, MemoryCategory, NewAgentMessage,
    ATTACHMENT_GC_GRACE_MS, GLOBAL_REMINDER_SCOPE_ID, SCHEMA_VERSION,
};
use serde_json::{json, Value};

const NOW_MS: i64 = 1_766_300_000_000;
const TZ_OFFSET_SECS: i32 = 8 * 3600;
const SAMPLE_HEX64: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let base =
            std::fs::canonicalize(std::env::temp_dir()).unwrap_or_else(|_| std::env::temp_dir());
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let path = base.join(format!("{prefix}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn default_ctx(active_island_id: Option<&str>) -> AgentToolContext {
    AgentToolContext {
        active_island_id: active_island_id.map(str::to_string),
        now_ms: NOW_MS,
        tz_offset_secs: TZ_OFFSET_SECS,
        locale: "zh-Hans".to_string(),
        ..Default::default()
    }
}

fn minimal_jpeg() -> Vec<u8> {
    vec![
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0xFF, 0xD9,
    ]
}

fn sample_pack_palette() -> ThemePackPalette {
    ThemePackPalette {
        light: ThemePackModePalette {
            bg_surface: "#F5F5F7".to_string(),
            bg_card: "#FFFFFF".to_string(),
            text_primary: "#111111".to_string(),
            text_secondary: "#52525B".to_string(),
            accent: "#1D4ED8".to_string(),
            accent_fg: "#FFFFFF".to_string(),
        },
        dark: ThemePackModePalette {
            bg_surface: "#161A20".to_string(),
            bg_card: "#1E232B".to_string(),
            text_primary: "#F4F4F5".to_string(),
            text_secondary: "#A1A1AA".to_string(),
            accent: "#60A5FA".to_string(),
            accent_fg: "#0B0D10".to_string(),
        },
    }
}

fn creative_studio_ir() -> Value {
    let palette_json = serde_json::to_value(sample_pack_palette()).expect("serialize palette");
    json!({
        "ir_version": "0.5",
        "meta": {
            "island_id": "creative_studio",
            "name": "创意工作室",
            "icon": "sparkles",
            "accent": "indigo"
        },
        "theme": {
            "style": "editorial_paper",
            "accent": "indigo",
            "pack_palette": palette_json
        },
        "schema": {
            "entities": {
                "issues": {
                    "fields": {
                        "title": { "field_type": "text", "required": true },
                        "status": {
                            "field_type": "enum",
                            "required": true,
                            "enum_values": ["open", "doing", "done"]
                        },
                        "note": { "field_type": "text", "required": false },
                        "cover_att": { "field_type": "text", "required": false },
                        "created_ts": { "field_type": "timestamp", "required": false }
                    }
                },
                "assets": {
                    "fields": {
                        "name": { "field_type": "text", "required": true }
                    }
                }
            }
        },
        "state": {},
        "queries": {
            "all_issues": {
                "entity": "issues",
                "aggregate": {},
                "compute": {}
            }
        },
        "actions": {
            "noop_tip": {
                "steps": [{ "op": "toast", "message": "已就绪" }]
            }
        },
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "创意工作室",
                "toolbar": [
                    {
                        "id": "btn_tip",
                        "type": "icon_button",
                        "icon": "plus.circle.fill",
                        "label": "添加",
                        "action": { "action": "noop_tip" }
                    }
                ],
                "children": [
                    {
                        "id": "shelf_covers",
                        "type": "cover_shelf",
                        "data": "queries.all_issues",
                        "cover_field": "cover_att",
                        "title": "{{item.title}}",
                        "subtitle": "{{item.status}}",
                        "columns": 2
                    },
                    {
                        "id": "gallery_assets",
                        "type": "media_gallery",
                        "data": "queries.all_issues",
                        "media_field": "cover_att",
                        "caption": "{{item.title}}"
                    },
                    {
                        "id": "list_issues",
                        "type": "list",
                        "data": "queries.all_issues",
                        "item_template": {
                            "id": "row_issue",
                            "type": "record_row",
                            "title": "{{item.title}}",
                            "subtitle": "{{item.status}}"
                        },
                        "empty_state": {
                            "id": "empty_issues",
                            "type": "empty_state",
                            "title": "暂无事项"
                        }
                    }
                ]
            }
        }
    })
}

fn caffeine_radar_ir() -> Value {
    json!({
        "ir_version": "0.5",
        "meta": {
            "island_id": "caffeine_radar",
            "name": "咖啡因雷达",
            "icon": "cup.and.saucer.fill",
            "accent": "amber"
        },
        "theme": {
            "style": "washi_journal",
            "accent": "amber"
        },
        "schema": {
            "entities": {
                "intake": {
                    "fields": {
                        "drink": { "field_type": "text", "required": true },
                        "caffeine_mg": {
                            "field_type": "number",
                            "required": true,
                            "min": 0.0,
                            "max": 1000.0
                        },
                        "size": {
                            "field_type": "enum",
                            "required": false,
                            "enum_values": ["tall", "grande", "venti"]
                        },
                        "note": { "field_type": "text", "required": false },
                        "taken_at": { "field_type": "timestamp", "required": false }
                    }
                }
            }
        },
        "state": {},
        "queries": {
            "all_intake": {
                "entity": "intake",
                "aggregate": {},
                "compute": {}
            }
        },
        "actions": {},
        "views": {
            "home": {
                "id": "caffeine_home",
                "type": "page",
                "title": "咖啡因雷达",
                "children": [
                    {
                        "id": "list_intake",
                        "type": "list",
                        "data": "queries.all_intake",
                        "item_template": {
                            "id": "row_intake",
                            "type": "record_row",
                            "title": "{{item.drink}}",
                            "subtitle": "{{item.caffeine_mg}} mg"
                        },
                        "empty_state": {
                            "id": "empty_intake",
                            "type": "empty_state",
                            "title": "暂无饮品"
                        }
                    }
                ]
            }
        }
    })
}

fn minimal_ledger_ir(category_filter: Option<&str>) -> Value {
    let mut query_obj = json!({
        "entity": "expense",
        "aggregate": {},
        "compute": {}
    });
    if let Some(expr) = category_filter {
        query_obj["filter"] = json!(expr);
    }
    json!({
        "ir_version": "0.5",
        "meta": {
            "island_id": "minimal_ledger",
            "name": "极简记账",
            "icon": "yensign.circle.fill",
            "accent": "emerald"
        },
        "theme": {
            "style": "native",
            "accent": "emerald"
        },
        "schema": {
            "entities": {
                "expense": {
                    "fields": {
                        "title": { "field_type": "text", "required": true },
                        "amount": { "field_type": "number", "required": true, "min": 0.0 },
                        "category": {
                            "field_type": "enum",
                            "required": true,
                            "enum_values": ["餐饮", "交通", "日用"]
                        },
                        "note": { "field_type": "text", "required": false },
                        "cover_att": { "field_type": "text", "required": false }
                    }
                }
            }
        },
        "state": {},
        "queries": {
            "filtered_expenses": query_obj
        },
        "actions": {
            "noop_tip": {
                "steps": [{ "op": "toast", "message": "已就绪" }]
            }
        },
        "views": {
            "home": {
                "id": "ledger_home",
                "type": "page",
                "title": "极简记账",
                "toolbar": [
                    {
                        "id": "btn_ledger_add",
                        "type": "icon_button",
                        "icon": "plus.circle.fill",
                        "label": "记一笔",
                        "action": { "action": "noop_tip" }
                    }
                ],
                "children": [
                    {
                        "id": "list_expenses",
                        "type": "list",
                        "data": "queries.filtered_expenses",
                        "item_template": {
                            "id": "row_expense",
                            "type": "record_row",
                            "title": "{{item.title}}",
                            "subtitle": "{{item.category}} · ¥{{item.amount}}"
                        },
                        "empty_state": {
                            "id": "empty_expenses",
                            "type": "empty_state",
                            "title": "暂无账单"
                        }
                    }
                ]
            }
        }
    })
}

fn seed_three_islands(storage: &HolmStorage) {
    let cs = creative_studio_ir();
    storage
        .create_island(
            "creative_studio",
            "创意工作室",
            &serde_json::to_string(&cs).unwrap(),
            "init creative studio",
            NOW_MS - 3_600_000,
        )
        .expect("seed creative_studio");

    let cr = caffeine_radar_ir();
    storage
        .create_island(
            "caffeine_radar",
            "咖啡因雷达",
            &serde_json::to_string(&cr).unwrap(),
            "init caffeine radar",
            NOW_MS - 2_400_000,
        )
        .expect("seed caffeine_radar");

    let ml = minimal_ledger_ir(None);
    storage
        .create_island(
            "minimal_ledger",
            "极简记账",
            &serde_json::to_string(&ml).unwrap(),
            "init minimal ledger",
            NOW_MS - 1_200_000,
        )
        .expect("seed minimal_ledger");
}

fn insert_record_with_binding(
    storage: &HolmStorage,
    island_id: &str,
    entity: &str,
    fields: Value,
    now_ms: i64,
) -> String {
    let head = storage.get_head_revision(island_id).expect("head rev");
    let ir: IslandIr = serde_json::from_str(&head.ir_json).expect("parse ir");
    let binding = ir_entity_binding(&ir, entity);
    let payload: BTreeMap<String, Value> = fields
        .as_object()
        .expect("object")
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    storage
        .insert_record(
            island_id,
            entity,
            head.schema_rev,
            payload,
            &binding,
            now_ms,
        )
        .expect("insert record")
        .record_id
}

fn caffeine_entity_spec() -> EntitySpec {
    let ir: IslandIr = serde_json::from_value(caffeine_radar_ir()).expect("parse caffeine ir");
    ir.schema
        .entities
        .get("intake")
        .cloned()
        .expect("intake entity")
}

// ---------------------------------------------------------------------------
// 1. TC-V050-AG-01: Prompt & Tool Schema token budget ratchets
// ---------------------------------------------------------------------------

#[test]
fn tc_v050_ag_01_prompt_and_tool_schema_budget_ratchets() {
    let shaper_tokens = estimate_tokens(SHAPER_SYSTEM_PROMPT);
    assert!(
        shaper_tokens <= SHAPER_PROMPT_TOKEN_BASELINE && shaper_tokens <= 1_385,
        "SHAPER_SYSTEM_PROMPT exceeded 1385 ratchet: {shaper_tokens}"
    );

    let agent_prompt_tokens = estimate_tokens(AGENT_LOOP_SYSTEM_PROMPT);
    assert!(
        agent_prompt_tokens <= AGENT_LOOP_PROMPT_TOKEN_LIMIT && agent_prompt_tokens <= 950,
        "AGENT_LOOP_SYSTEM_PROMPT exceeded 950 ratchet: {agent_prompt_tokens}"
    );

    let full_schema_tokens = estimate_tokens(&agent_tool_schemas_json(AgentToolProfile::Full));
    assert!(
        full_schema_tokens <= AGENT_TOOLS_SCHEMA_TOKEN_LIMIT && full_schema_tokens <= 2_000,
        "Full tool schema exceeded 2000 ratchet: {full_schema_tokens}"
    );

    let core_schema_tokens = estimate_tokens(&agent_tool_schemas_json(AgentToolProfile::Core));
    assert!(
        core_schema_tokens <= CORE_TOOLS_SCHEMA_TOKEN_LIMIT && core_schema_tokens <= 1_000,
        "Core tool schema exceeded 1000 ratchet: {core_schema_tokens}"
    );

    let full_menu_tokens = estimate_tokens(&render_compact_tools_menu(AgentToolProfile::Full));
    assert!(
        full_menu_tokens <= FULL_COMPACT_MENU_TOKEN_LIMIT && full_menu_tokens <= 900,
        "Full compact menu exceeded 900 ratchet: {full_menu_tokens}"
    );

    let core_menu_tokens = estimate_tokens(&render_compact_tools_menu(AgentToolProfile::Core));
    assert!(
        core_menu_tokens <= CORE_COMPACT_MENU_TOKEN_LIMIT && core_menu_tokens <= 550,
        "Core compact menu exceeded 550 ratchet: {core_menu_tokens}"
    );

    let full_schemas = agent_tool_schemas(AgentToolProfile::Full);
    let core_schemas = agent_tool_schemas(AgentToolProfile::Core);
    assert_eq!(AGENT_TOOL_CATALOG.len(), 27);
    assert_eq!(full_schemas.len(), 27);

    let full_names: HashSet<&str> = full_schemas
        .iter()
        .map(|s| {
            assert_eq!(s["type"].as_str(), Some("function"));
            let f = &s["function"];
            let name = f["name"].as_str().expect("function name");
            assert!(!name.is_empty());
            assert!(!f["description"].as_str().unwrap_or("").is_empty());
            assert_eq!(f["parameters"]["type"].as_str(), Some("object"));
            name
        })
        .collect();
    assert_eq!(full_names.len(), 27);
    for meta in AGENT_TOOL_CATALOG {
        assert!(
            full_names.contains(meta.name),
            "catalog tool '{}' missing from schema list",
            meta.name
        );
    }
    for core_tool in &core_schemas {
        let name = core_tool["function"]["name"].as_str().unwrap();
        assert!(full_names.contains(name));
    }
    assert!(core_schemas.len() < full_schemas.len());
}

// ---------------------------------------------------------------------------
// 2. TC-V050-AG-06 / 07 / 12: Cross-island read-only, activity & caps
// ---------------------------------------------------------------------------

#[test]
fn tc_v050_ag_06_07_12_cross_island_activity_queries_aggregates_and_privacy_caps() {
    let dir = TempDirGuard::new("holm-ws5-cross-island");
    let db_path = dir.path.join("holm.sqlite");
    let storage = HolmStorage::open(&db_path).expect("open sqlite v7");
    seed_three_islands(&storage);

    // Creative studio: 2 issues (with standalone & embedded 64-hex attachment IDs)
    insert_record_with_binding(
        &storage,
        "creative_studio",
        "issues",
        json!({ "title": "首页配色", "status": "doing", "cover_att": SAMPLE_HEX64, "note": format!("参考图 {SAMPLE_HEX64}") }),
        NOW_MS - 300_000,
    );
    insert_record_with_binding(
        &storage,
        "creative_studio",
        "issues",
        json!({ "title": "导出动画", "status": "open" }),
        NOW_MS - 200_000,
    );

    // Caffeine radar: 3 intakes
    for (i, (drink, mg)) in [("冰美式", 150.0), ("拿铁", 75.0), ("冷萃", 200.0)]
        .into_iter()
        .enumerate()
    {
        insert_record_with_binding(
            &storage,
            "caffeine_radar",
            "intake",
            json!({ "drink": drink, "caffeine_mg": mg, "size": "grande" }),
            NOW_MS - 180_000 + (i as i64) * 1_000,
        );
    }

    // Minimal ledger: 60 expenses to exercise default 30 / hard cap 50 limits
    for i in 0..60 {
        insert_record_with_binding(
            &storage,
            "minimal_ledger",
            "expense",
            json!({
                "title": format!("午饭 #{i}"),
                "amount": 20.0 + (i as f64),
                "category": "餐饮",
                "cover_att": SAMPLE_HEX64,
                "note": format!("小票 {SAMPLE_HEX64}")
            }),
            NOW_MS - 100_000 + (i as i64) * 100,
        );
    }

    let mut state = AgentToolState::new();
    let ctx = default_ctx(Some("creative_studio"));

    // list_islands
    let islands_out = dispatch_agent_tool(&storage, &mut state, &ctx, "list_islands", "{}");
    assert!(islands_out.ok);
    let islands_json: Value = serde_json::from_str(&islands_out.payload_json).unwrap();
    let islands = islands_json["islands"].as_array().unwrap();
    assert_eq!(islands.len(), 3);
    let counts: BTreeMap<String, u64> = islands
        .iter()
        .map(|i| {
            (
                i["island_id"].as_str().unwrap().to_string(),
                i["record_count"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(counts.get("creative_studio"), Some(&2));
    assert_eq!(counts.get("caffeine_radar"), Some(&3));
    assert_eq!(counts.get("minimal_ledger"), Some(&60));

    // get_recent_activity(days=7): cross-island summary + redaction + hard caps
    let act_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "get_recent_activity",
        &json!({ "days": 7 }).to_string(),
    );
    assert!(act_out.ok);
    assert!(!act_out.payload_json.contains(SAMPLE_HEX64));
    let act: Value = serde_json::from_str(&act_out.payload_json).unwrap();
    assert_eq!(act["days"].as_u64(), Some(7));
    assert_eq!(act["limit"].as_u64(), Some(30));
    let items = act["items"].as_array().unwrap();
    assert_eq!(items.len(), 30);
    // Chronological descending order
    for win in items.windows(2) {
        assert!(win[0]["timestamp_ms"].as_i64() >= win[1]["timestamp_ms"].as_i64());
    }
    // by_island_counts covers all 3 islands (records + 1 init revision each)
    let by_island = act["by_island_counts"].as_object().unwrap();
    assert_eq!(by_island.len(), 3);
    assert!(by_island["creative_studio"].as_u64().unwrap() >= 2);
    assert!(by_island["caffeine_radar"].as_u64().unwrap() >= 3);
    assert!(by_island["minimal_ledger"].as_u64().unwrap() >= 30);

    // Hard caps: days=999 -> 30, limit=999 -> 50
    let capped_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "get_recent_activity",
        &json!({ "days": 999, "limit": 999 }).to_string(),
    );
    assert!(capped_out.ok);
    let capped: Value = serde_json::from_str(&capped_out.payload_json).unwrap();
    assert_eq!(capped["days"].as_u64(), Some(30));
    assert_eq!(capped["limit"].as_u64(), Some(50));
    assert_eq!(capped["items"].as_array().unwrap().len(), 50);

    // query_records default 30, hard cap 50, strips sync meta & redacts 64-hex attachment IDs
    let q_def = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "query_records",
        &json!({ "island_id": "minimal_ledger", "entity": "expense" }).to_string(),
    );
    assert!(q_def.ok);
    assert!(!q_def.payload_json.contains(SAMPLE_HEX64));
    assert!(q_def.payload_json.contains("[图片附件]"));
    for forbidden in [
        "hlc_ts",
        "field_hlcs_json",
        "deleted_hlc",
        "device_id",
        "sync_",
    ] {
        assert!(!q_def.payload_json.contains(forbidden));
    }
    let q_def_val: Value = serde_json::from_str(&q_def.payload_json).unwrap();
    assert_eq!(q_def_val["records"].as_array().unwrap().len(), 30);

    let q_cap = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "query_records",
        &json!({ "island_id": "minimal_ledger", "entity": "expense", "limit": 999 }).to_string(),
    );
    assert!(q_cap.ok);
    let q_cap_val: Value = serde_json::from_str(&q_cap.payload_json).unwrap();
    assert_eq!(q_cap_val["records"].as_array().unwrap().len(), 50);

    // aggregate_records across caffeine_radar & minimal_ledger
    let sum_caf = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "aggregate_records",
        &json!({ "island_id": "caffeine_radar", "entity": "intake", "metric": "sum", "field": "caffeine_mg" }).to_string(),
    );
    assert!(sum_caf.ok);
    let sum_val: Value = serde_json::from_str(&sum_caf.payload_json).unwrap();
    assert_eq!(sum_val["value"].as_f64(), Some(425.0));

    let avg_caf = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "aggregate_records",
        &json!({ "island_id": "caffeine_radar", "entity": "intake", "metric": "avg", "field": "caffeine_mg" }).to_string(),
    );
    let avg_val: Value = serde_json::from_str(&avg_caf.payload_json).unwrap();
    assert!((avg_val["value"].as_f64().unwrap() - (425.0 / 3.0)).abs() < 1e-6);

    let max_caf = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "aggregate_records",
        &json!({ "island_id": "caffeine_radar", "entity": "intake", "metric": "max", "field": "caffeine_mg" }).to_string(),
    );
    assert_eq!(
        serde_json::from_str::<Value>(&max_caf.payload_json).unwrap()["value"].as_f64(),
        Some(200.0)
    );

    let min_caf = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "aggregate_records",
        &json!({ "island_id": "caffeine_radar", "entity": "intake", "metric": "min", "field": "caffeine_mg" }).to_string(),
    );
    assert_eq!(
        serde_json::from_str::<Value>(&min_caf.payload_json).unwrap()["value"].as_f64(),
        Some(75.0)
    );

    let cnt_ledger = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "aggregate_records",
        &json!({ "island_id": "minimal_ledger", "entity": "expense", "metric": "count" })
            .to_string(),
    );
    assert_eq!(
        serde_json::from_str::<Value>(&cnt_ledger.payload_json).unwrap()["value"].as_u64(),
        Some(60)
    );
}

// ---------------------------------------------------------------------------
// 3. TC-V050-AG-08 / 10 / 32 / 35: Record write, cross-island route & undo
// ---------------------------------------------------------------------------

#[test]
fn tc_v050_ag_08_10_32_35_add_record_cross_island_route_undo_and_implicit_batch_guard() {
    let storage = HolmStorage::open_in_memory().expect("open memory storage");
    seed_three_islands(&storage);
    let mut state = AgentToolState::new();
    let ctx = default_ctx(Some("creative_studio"));

    // Same-island capture: "记一个今天有 bug"
    let bug_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "add_record",
        &json!({
            "island_id": "creative_studio",
            "entity": "issues",
            "fields": { "title": "今天有 bug", "status": "open" }
        })
        .to_string(),
    );
    assert!(bug_out.ok);
    let bug_val: Value = serde_json::from_str(&bug_out.payload_json).unwrap();
    let bug_id = bug_val["record_id"].as_str().unwrap().to_string();
    assert_eq!(bug_val["routed_from_other_island"].as_bool(), Some(false));
    assert!(storage
        .get_record("creative_studio", "issues", &bug_id)
        .unwrap()
        .is_some());

    // Undo add_record -> soft-deleted
    let bug_undo = bug_out.undo_token.expect("undo token");
    assert!(undo_agent_action(&storage, &mut state, &bug_undo, NOW_MS + 2_000).unwrap());
    assert!(storage
        .get_record("creative_studio", "issues", &bug_id)
        .unwrap()
        .is_none());
    // Consumed / expired token returns Ok(false)
    assert!(!undo_agent_action(&storage, &mut state, &bug_undo, NOW_MS + 2_001).unwrap());

    // Cross-island auto-routing: from creative_studio into caffeine_radar
    let caf_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "add_record",
        &json!({
            "island_id": "caffeine_radar",
            "entity": "intake",
            "fields": { "drink": "冰美式", "caffeine_mg": 150, "size": "grande" }
        })
        .to_string(),
    );
    assert!(caf_out.ok);
    let caf_val: Value = serde_json::from_str(&caf_out.payload_json).unwrap();
    let caf_id = caf_val["record_id"].as_str().unwrap().to_string();
    assert_eq!(caf_val["routed_from_other_island"].as_bool(), Some(true));
    assert!(storage
        .get_record("caffeine_radar", "intake", &caf_id)
        .unwrap()
        .is_some());

    // Single update_record + undo restores previous value
    let upd_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "update_record",
        &json!({
            "island_id": "caffeine_radar",
            "entity": "intake",
            "record_id": caf_id,
            "fields": { "caffeine_mg": 220 }
        })
        .to_string(),
    );
    assert!(upd_out.ok);
    assert_eq!(
        storage
            .get_record("caffeine_radar", "intake", &caf_id)
            .unwrap()
            .unwrap()
            .payload
            .get("caffeine_mg"),
        Some(&json!(220))
    );
    assert!(undo_agent_action(
        &storage,
        &mut state,
        upd_out.undo_token.as_deref().unwrap(),
        NOW_MS + 3_000
    )
    .unwrap());
    assert_eq!(
        storage
            .get_record("caffeine_radar", "intake", &caf_id)
            .unwrap()
            .unwrap()
            .payload
            .get("caffeine_mg"),
        Some(&json!(150))
    );

    // Single delete_record + undo resurrects via restore_record
    let del_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "delete_record",
        &json!({
            "island_id": "caffeine_radar",
            "entity": "intake",
            "record_id": caf_id
        })
        .to_string(),
    );
    assert!(del_out.ok);
    assert!(storage
        .get_record("caffeine_radar", "intake", &caf_id)
        .unwrap()
        .is_none());
    assert!(undo_agent_action(
        &storage,
        &mut state,
        del_out.undo_token.as_deref().unwrap(),
        NOW_MS + 4_000
    )
    .unwrap());
    assert!(storage
        .get_record("caffeine_radar", "intake", &caf_id)
        .unwrap()
        .is_some());

    // Implicit batch guard: 2nd update/delete in same run must return BATCH_CONFIRM_REQUIRED
    let mut second_ctx = ctx.clone();
    second_ctx.run_mutation_count = 1;
    let blocked_upd = dispatch_agent_tool(
        &storage,
        &mut state,
        &second_ctx,
        "update_record",
        &json!({
            "island_id": "caffeine_radar",
            "entity": "intake",
            "record_id": caf_id,
            "fields": { "caffeine_mg": 300 }
        })
        .to_string(),
    );
    assert!(!blocked_upd.ok);
    assert_eq!(
        blocked_upd.error_code.as_deref(),
        Some("BATCH_CONFIRM_REQUIRED")
    );
    let blocked_del = dispatch_agent_tool(
        &storage,
        &mut state,
        &second_ctx,
        "delete_record",
        &json!({
            "island_id": "caffeine_radar",
            "entity": "intake",
            "record_id": caf_id
        })
        .to_string(),
    );
    assert!(!blocked_del.ok);
    assert_eq!(
        blocked_del.error_code.as_deref(),
        Some("BATCH_CONFIRM_REQUIRED")
    );

    // Undo cross-island add_record
    assert!(undo_agent_action(
        &storage,
        &mut state,
        caf_out.undo_token.as_deref().unwrap(),
        NOW_MS + 5_000
    )
    .unwrap());
    assert!(storage
        .get_record("caffeine_radar", "intake", &caf_id)
        .unwrap()
        .is_none());
}

// ---------------------------------------------------------------------------
// 4. TC-V050-AG-24 / 34: Deterministic set_theme via PatchOp::ThemeUpdate
// ---------------------------------------------------------------------------

#[test]
fn tc_v050_ag_24_34_set_theme_emits_theme_update_clears_palette_and_zero_spurious_diffs() {
    let storage = HolmStorage::open_in_memory().expect("open memory storage");
    seed_three_islands(&storage);
    let orig_ir: IslandIr = serde_json::from_str(
        &storage
            .get_head_revision("creative_studio")
            .unwrap()
            .ir_json,
    )
    .unwrap();
    assert!(orig_ir.theme.as_ref().unwrap().pack_palette.is_some());

    let mut state = AgentToolState::new();
    let ctx = default_ctx(Some("creative_studio"));
    let out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "set_theme",
        &json!({
            "island_id": "creative_studio",
            "style": "复古掌机",
            "accent_color": "amber",
            "font": "mono",
            "surface": "flat",
            "banner": "grid"
        })
        .to_string(),
    );
    assert!(out.ok);
    assert_eq!(out.side_effect, AgentToolSideEffect::SandboxPreview);
    let preview_id = out.preview_id.expect("preview_id");
    let payload: Value = serde_json::from_str(&out.payload_json).unwrap();
    assert_eq!(payload["scope"].as_str(), Some("theme"));
    assert_eq!(
        payload["theme_patch"]["style"].as_str(),
        Some("retro_arcade")
    );
    assert_eq!(payload["theme_patch"]["accent"].as_str(), Some("amber"));
    assert_eq!(payload["theme_patch"]["typography"].as_str(), Some("mono"));
    assert_eq!(payload["theme_patch"]["surface"].as_str(), Some("flat"));
    assert_eq!(payload["theme_patch"]["banner"].as_str(), Some("grid"));
    assert_eq!(payload["dry_run"]["passed"].as_bool(), Some(true));

    // SQLite HEAD revision must remain untouched before user confirms preview.
    let still_head: IslandIr = serde_json::from_str(
        &storage
            .get_head_revision("creative_studio")
            .unwrap()
            .ir_json,
    )
    .unwrap();
    assert_eq!(
        still_head.theme.as_ref().unwrap().style,
        ThemeStyle::EditorialPaper
    );
    assert!(still_head.theme.as_ref().unwrap().pack_palette.is_some());

    // Inspect stored SandboxPreview bundle & candidate IR
    let (candidate_ir_json, patch_json) = match state.pending.get(&preview_id) {
        Some(AgentPendingItem::SandboxPreview {
            candidate_ir_json,
            patch_json,
            is_create,
            ..
        }) => {
            assert!(!is_create);
            (candidate_ir_json.clone(), patch_json.clone().unwrap())
        }
        other => panic!("expected SandboxPreview, got {other:?}"),
    };

    let bundle: PatchBundle = serde_json::from_str(&patch_json).expect("patch bundle");
    assert_eq!(bundle.ops.len(), 1);
    assert!(matches!(bundle.ops[0], PatchOp::ThemeUpdate { .. }));

    let candidate_ir: IslandIr = serde_json::from_str(&candidate_ir_json).expect("candidate ir");
    let new_theme = candidate_ir.theme.as_ref().expect("candidate theme");
    assert_eq!(new_theme.style, ThemeStyle::RetroArcade);
    assert_eq!(new_theme.typography, ThemeTypography::Mono);
    assert_eq!(new_theme.banner, ThemeBanner::Grid);
    assert_eq!(
        new_theme.pack_palette, None,
        "switching preset style must clear stale pack_palette"
    );

    // Diff must contain strictly 1 Theme item and ZERO spurious view diffs.
    let diff = diff_ir(&orig_ir, &candidate_ir);
    assert_eq!(
        diff.summary_items.len(),
        1,
        "expected only Theme diff, got: {:?}",
        diff.summary_items
    );
    assert_eq!(diff.summary_items[0].scope, ChangeScope::Theme);

    // Rendering the candidate IR populates ResolvedArena.theme cleanly.
    let arena = build_resolved_arena(
        &candidate_ir,
        &storage,
        "creative_studio",
        "home",
        &BTreeMap::new(),
        &BTreeMap::new(),
        EvalClock::new(NOW_MS, TZ_OFFSET_SECS),
        1,
        None,
    )
    .expect("build resolved arena");
    let arena_theme = arena.theme.expect("arena.theme populated");
    assert_eq!(arena_theme.style, ThemeStyle::RetroArcade);
    assert_eq!(arena_theme.pack_palette, None);
}

// ---------------------------------------------------------------------------
// 5. TC-V050-AG-15 / 16: dry_run_preview self-check & self-heal loop
// ---------------------------------------------------------------------------

#[test]
fn tc_v050_ag_15_16_dry_run_preview_detects_enum_mismatch_unresolved_binding_and_heals() {
    let storage = HolmStorage::open_in_memory().expect("open memory storage");
    seed_three_islands(&storage);
    insert_record_with_binding(
        &storage,
        "minimal_ledger",
        "expense",
        json!({ "title": "牛肉面", "amount": 32.0, "category": "餐饮" }),
        NOW_MS - 5_000,
    );
    insert_record_with_binding(
        &storage,
        "minimal_ledger",
        "expense",
        json!({ "title": "奶茶", "amount": 18.0, "category": "餐饮" }),
        NOW_MS - 4_000,
    );

    let mut state = AgentToolState::new();
    let ctx = default_ctx(Some("minimal_ledger"));

    // Round 1a: wrong enum filter ("expense" while SQLite holds "餐饮") on a Chart-only view
    // fires BOTH enum_filter_mismatches AND empty_data_warnings genuinely.
    let mut bad_chart_ir = minimal_ledger_ir(Some("category == \"expense\""));
    bad_chart_ir["views"]["home"]["children"] = json!([
        {
            "id": "chart_expenses",
            "type": "chart",
            "chart_type": "bar",
            "data": "queries.filtered_expenses",
            "x": "title",
            "y": "amount",
            "title": "支出柱状图"
        }
    ]);
    let bad_chart_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "dry_run_preview",
        &json!({
            "island_id": "minimal_ledger",
            "candidate_ir_json": serde_json::to_string(&bad_chart_ir).unwrap()
        })
        .to_string(),
    );
    assert!(bad_chart_out.ok);
    let bad_chart_report: Value = serde_json::from_str(&bad_chart_out.payload_json).unwrap();
    assert_eq!(bad_chart_report["passed"].as_bool(), Some(false));
    let chart_mismatches = bad_chart_report["enum_filter_mismatches"]
        .as_array()
        .unwrap();
    assert_eq!(chart_mismatches.len(), 1);
    assert_eq!(
        chart_mismatches[0]["filter_value"].as_str(),
        Some("expense")
    );
    assert!(chart_mismatches[0]["actual_values"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v.as_str() == Some("餐饮")));
    assert_eq!(
        bad_chart_report["view_hits"][0]["matched_rows"].as_u64(),
        Some(0)
    );
    assert!(
        !bad_chart_report["empty_data_warnings"]
            .as_array()
            .unwrap()
            .is_empty(),
        "expected empty_data_warnings on empty chart view, got: {bad_chart_report}"
    );

    // Round 1b: wrong enum filter on a List view (empty_state is mandatory on List IR).
    // With the dry_run_preview.rs fix, empty_state placeholders are no longer counted as data
    // rows, so BOTH `enum_filter_mismatches` AND `empty_data_warnings` fire on empty List views.
    let bad_ir = minimal_ledger_ir(Some("category == \"expense\""));
    let bad_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "dry_run_preview",
        &json!({
            "island_id": "minimal_ledger",
            "candidate_ir_json": serde_json::to_string(&bad_ir).unwrap()
        })
        .to_string(),
    );
    assert!(bad_out.ok);
    let bad_report: Value = serde_json::from_str(&bad_out.payload_json).unwrap();
    assert_eq!(bad_report["passed"].as_bool(), Some(false));
    assert_eq!(
        bad_report["view_hits"][0]["matched_rows"].as_u64(),
        Some(0),
        "empty List view must report matched_rows == 0 (excluding empty_state placeholder)"
    );
    assert!(
        !bad_report["empty_data_warnings"]
            .as_array()
            .unwrap()
            .is_empty(),
        "expected empty_data_warnings on empty List view, got: {bad_report}"
    );
    let mismatches = bad_report["enum_filter_mismatches"].as_array().unwrap();
    assert_eq!(mismatches.len(), 1);
    assert_eq!(mismatches[0]["filter_value"].as_str(), Some("expense"));
    assert!(mismatches[0]["actual_values"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v.as_str() == Some("餐饮")));

    // Round 2: unresolved template binding {{queries.missing.val}}
    let mut unresolved_ir = minimal_ledger_ir(Some("category == \"餐饮\""));
    unresolved_ir["views"]["home"]["children"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id": "broken_text",
            "type": "text",
            "content": "{{queries.missing.val}}"
        }));
    let unr_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "dry_run_preview",
        &json!({
            "island_id": "minimal_ledger",
            "candidate_ir_json": serde_json::to_string(&unresolved_ir).unwrap()
        })
        .to_string(),
    );
    // Item109 P1-3: a statically undefined query reference is a Gate 2
    // `unknown_query_ref` violation. dry_run_preview candidate/ops/head now run the
    // same L1 repair + Gates as create/patch, so this is a hard, recoverable
    // VALIDATION_FAILED tool error carrying the gate code/hint rather than an
    // ok/passed=false report. The model can still heal it (Round 3 below).
    assert!(
        !unr_out.ok,
        "gate-invalid candidate must hard-fail: {}",
        unr_out.payload_json
    );
    assert_eq!(unr_out.error_code.as_deref(), Some("VALIDATION_FAILED"));
    let unr_envelope: Value = serde_json::from_str(&unr_out.payload_json).unwrap();
    let unr_errors: Value = serde_json::from_str(unr_envelope["error"].as_str().unwrap()).unwrap();
    let unr_errs = unr_errors.as_array().unwrap();
    assert!(
        unr_errs
            .iter()
            .any(|e| e["code"].as_str() == Some("unknown_query_ref")),
        "expected unknown_query_ref gate error, got: {unr_errors}"
    );

    // Round 3: healed IR matching real enum value "餐饮"
    let good_ir = minimal_ledger_ir(Some("category == \"餐饮\""));
    let good_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "dry_run_preview",
        &json!({
            "island_id": "minimal_ledger",
            "candidate_ir_json": serde_json::to_string(&good_ir).unwrap()
        })
        .to_string(),
    );
    assert!(good_out.ok);
    let good_report: Value = serde_json::from_str(&good_out.payload_json).unwrap();
    assert_eq!(good_report["passed"].as_bool(), Some(true));
    assert!(good_report["enum_filter_mismatches"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(good_report["empty_data_warnings"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(good_report["unresolved_bindings"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(
        good_report["view_hits"][0]["matched_rows"].as_u64(),
        Some(2)
    );
}

// ---------------------------------------------------------------------------
// 6. TC-V050-AG-09: propose_batch_mutation atomic tx rollback & undo_batch
// ---------------------------------------------------------------------------

#[test]
fn tc_v050_ag_09_propose_batch_mutation_atomic_rollback_and_full_undo() {
    let storage = HolmStorage::open_in_memory().expect("open memory storage");
    seed_three_islands(&storage);
    let r1 = insert_record_with_binding(
        &storage,
        "minimal_ledger",
        "expense",
        json!({ "title": "旧咖啡", "amount": 25.0, "category": "餐饮" }),
        NOW_MS - 10_000,
    );
    let r2 = insert_record_with_binding(
        &storage,
        "minimal_ledger",
        "expense",
        json!({ "title": "待删除记录", "amount": 10.0, "category": "日用" }),
        NOW_MS - 9_000,
    );
    let oplog_before = storage.list_oplog("minimal_ledger", false).unwrap().len();

    let mut state = AgentToolState::new();
    let ctx = default_ctx(Some("minimal_ledger"));

    // Part A: 3rd item fails (missing record_id) -> entire batch rolls back atomically!
    let fail_prop = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "propose_batch_mutation",
        &json!({
            "summary": "应整批回滚",
            "items": [
                {
                    "op": "create",
                    "island_id": "minimal_ledger",
                    "entity": "expense",
                    "fields": { "title": "不应落库", "amount": 88.0, "category": "交通" }
                },
                {
                    "op": "update",
                    "island_id": "minimal_ledger",
                    "entity": "expense",
                    "record_id": r1,
                    "fields": { "amount": 999.0 }
                },
                {
                    "op": "delete",
                    "island_id": "minimal_ledger",
                    "entity": "expense",
                    "record_id": "nonexistent_record_for_rollback_test"
                }
            ]
        })
        .to_string(),
    );
    assert!(fail_prop.ok);
    assert_eq!(fail_prop.side_effect, AgentToolSideEffect::BatchConfirm);
    // Proposal itself writes 0 rows.
    assert_eq!(
        storage
            .list_records("minimal_ledger", "expense", None)
            .unwrap()
            .len(),
        2
    );
    let fail_ops: Vec<BatchMutationOp> = match state
        .pending
        .remove(fail_prop.preview_id.as_deref().unwrap())
    {
        Some(AgentPendingItem::BatchConfirm { ops, .. }) => ops,
        other => panic!("expected BatchConfirm, got {other:?}"),
    };
    let tx_err = storage.apply_batch_mutations_tx(&fail_ops, NOW_MS + 1_000);
    assert!(tx_err.is_err(), "failing 3rd item must abort transaction");
    // Verify zero partial mutations & zero oplog growth.
    assert_eq!(
        storage
            .list_records("minimal_ledger", "expense", None)
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        storage
            .get_record("minimal_ledger", "expense", &r1)
            .unwrap()
            .unwrap()
            .payload
            .get("amount"),
        Some(&json!(25.0))
    );
    assert!(storage
        .get_record("minimal_ledger", "expense", &r2)
        .unwrap()
        .is_some());
    assert_eq!(
        storage.list_oplog("minimal_ledger", false).unwrap().len(),
        oplog_before
    );

    // Part B: valid mixed create + update + delete -> commit -> undo_batch restores all
    let ok_prop = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "propose_batch_mutation",
        &json!({
            "summary": "整理账单",
            "items": [
                {
                    "op": "create",
                    "island_id": "minimal_ledger",
                    "entity": "expense",
                    "fields": { "title": "新地铁票", "amount": 6.0, "category": "交通" }
                },
                {
                    "op": "update",
                    "island_id": "minimal_ledger",
                    "entity": "expense",
                    "record_id": r1,
                    "fields": { "title": "新咖啡", "amount": 30.0 }
                },
                {
                    "op": "delete",
                    "island_id": "minimal_ledger",
                    "entity": "expense",
                    "record_id": r2
                }
            ]
        })
        .to_string(),
    );
    assert!(ok_prop.ok);
    let ok_ops = match state.pending.remove(ok_prop.preview_id.as_deref().unwrap()) {
        Some(AgentPendingItem::BatchConfirm { ops, .. }) => ops,
        other => panic!("expected BatchConfirm, got {other:?}"),
    };
    let outcome = storage
        .apply_batch_mutations_tx(&ok_ops, NOW_MS + 2_000)
        .expect("commit mixed batch");
    assert_eq!(outcome.created_ids.len(), 1);
    assert_eq!(outcome.updated_ids, vec![r1.clone()]);
    assert_eq!(outcome.deleted_ids, vec![r2.clone()]);
    assert_eq!(
        storage
            .get_record("minimal_ledger", "expense", &r1)
            .unwrap()
            .unwrap()
            .payload
            .get("title"),
        Some(&json!("新咖啡"))
    );
    assert!(storage
        .get_record("minimal_ledger", "expense", &r2)
        .unwrap()
        .is_none());

    let batch_undo_token = state.insert_undo(AgentUndoEntry::Batch {
        entries: outcome.undo_entries,
    });
    assert!(undo_agent_action(&storage, &mut state, &batch_undo_token, NOW_MS + 3_000).unwrap());
    assert!(storage
        .get_record("minimal_ledger", "expense", &outcome.created_ids[0])
        .unwrap()
        .is_none());
    assert_eq!(
        storage
            .get_record("minimal_ledger", "expense", &r1)
            .unwrap()
            .unwrap()
            .payload
            .get("title"),
        Some(&json!("旧咖啡"))
    );
    assert_eq!(
        storage
            .get_record("minimal_ledger", "expense", &r1)
            .unwrap()
            .unwrap()
            .payload
            .get("amount"),
        Some(&json!(25.0))
    );
    assert!(storage
        .get_record("minimal_ledger", "expense", &r2)
        .unwrap()
        .is_some());
}

// ---------------------------------------------------------------------------
// 7. TC-V050-AG-11: list_revisions + preview_rollback with 0 record loss
// ---------------------------------------------------------------------------

#[test]
fn tc_v050_ag_11_list_revisions_and_preview_rollback_preserve_all_records() {
    let storage = HolmStorage::open_in_memory().expect("open memory storage");
    seed_three_islands(&storage);
    let r1 = insert_record_with_binding(
        &storage,
        "caffeine_radar",
        "intake",
        json!({ "drink": "美式", "caffeine_mg": 120.0, "size": "tall" }),
        NOW_MS - 20_000,
    );
    let rev1 = storage.get_head_revision("caffeine_radar").unwrap();

    // Evolve across 3 more revisions
    for (idx, title) in [
        (2, "咖啡因雷达 v2"),
        (3, "咖啡因雷达 v3"),
        (4, "咖啡因雷达 v4"),
    ] {
        let mut ir: Value = serde_json::from_str(&rev1.ir_json).unwrap();
        ir["views"]["home"]["title"] = json!(title);
        storage
            .commit_revision(
                "caffeine_radar",
                None,
                &serde_json::to_string(&ir).unwrap(),
                None,
                &format!("演进 v{idx}"),
                false,
                NOW_MS - 10_000 + idx * 1_000,
            )
            .expect("commit revision");
    }

    let mut state = AgentToolState::new();
    let ctx = default_ctx(Some("caffeine_radar"));

    // limit=2 truncation & exact is_head flag
    let limited_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "list_revisions",
        &json!({ "island_id": "caffeine_radar", "limit": 2 }).to_string(),
    );
    assert!(limited_out.ok);
    let limited: Value = serde_json::from_str(&limited_out.payload_json).unwrap();
    let limited_revs = limited["revisions"].as_array().unwrap();
    assert_eq!(limited_revs.len(), 2);
    assert_eq!(
        limited_revs
            .iter()
            .filter(|r| r["is_head"].as_bool() == Some(true))
            .count(),
        1
    );

    // limit=10 returns all 4 revisions
    let all_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "list_revisions",
        &json!({ "island_id": "caffeine_radar", "limit": 10 }).to_string(),
    );
    assert!(all_out.ok);
    let all_revs = serde_json::from_str::<Value>(&all_out.payload_json).unwrap()["revisions"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(all_revs.len(), 4);

    // preview_rollback to rev1
    let rb_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "preview_rollback",
        &json!({ "island_id": "caffeine_radar", "rev_id": rev1.rev_id }).to_string(),
    );
    assert!(rb_out.ok);
    assert_eq!(rb_out.side_effect, AgentToolSideEffect::SandboxPreview);
    let rb_payload: Value = serde_json::from_str(&rb_out.payload_json).unwrap();
    assert_eq!(rb_payload["dry_run"]["passed"].as_bool(), Some(true));
    let rb_preview_id = rb_out.preview_id.expect("rollback preview_id");
    let rb_ir_json = match state.pending.remove(&rb_preview_id) {
        Some(AgentPendingItem::SandboxPreview {
            candidate_ir_json, ..
        }) => candidate_ir_json,
        other => panic!("expected SandboxPreview, got {other:?}"),
    };

    // Apply rollback revision and confirm 0 record loss.
    storage
        .commit_revision(
            "caffeine_radar",
            None,
            &rb_ir_json,
            None,
            "回滚至初始版",
            false,
            NOW_MS + 1_000,
        )
        .expect("commit rollback");
    let head_after = storage.get_head_revision("caffeine_radar").unwrap();
    assert_eq!(head_after.ir_json, rev1.ir_json);
    let rec = storage
        .get_record("caffeine_radar", "intake", &r1)
        .unwrap()
        .expect("record must survive rollback");
    assert_eq!(rec.payload.get("drink"), Some(&json!("美式")));
    assert_eq!(rec.payload.get("caffeine_mg"), Some(&json!(120.0)));
}

// ---------------------------------------------------------------------------
// 8. TC-V050-AG-18: Schema-on-Write (unknown field -> two-choice -> patch)
// ---------------------------------------------------------------------------

#[test]
fn tc_v050_ag_18_schema_on_write_two_choice_and_field_addition_preview() {
    let storage = HolmStorage::open_in_memory().expect("open memory storage");
    seed_three_islands(&storage);
    let mut state = AgentToolState::new();
    let ctx = default_ctx(Some("minimal_ledger"));

    // Attempt to write unknown field "报销单号" -> SCHEMA_CHOICE_REQUIRED
    let choice_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "add_record",
        &json!({
            "island_id": "minimal_ledger",
            "entity": "expense",
            "fields": {
                "title": "打车",
                "amount": 68.0,
                "category": "交通",
                "报销单号": "#402"
            }
        })
        .to_string(),
    );
    assert!(!choice_out.ok);
    assert_eq!(
        choice_out.error_code.as_deref(),
        Some("SCHEMA_CHOICE_REQUIRED")
    );
    assert!(choice_out.payload_json.contains("报销单号"));

    // Branch 1 ("放备注"): succeeds immediately
    let note_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "add_record",
        &json!({
            "island_id": "minimal_ledger",
            "entity": "expense",
            "fields": {
                "title": "打车",
                "amount": 68.0,
                "category": "交通",
                "note": "报销单号 #402"
            }
        })
        .to_string(),
    );
    assert!(note_out.ok);

    // Branch 2 ("新增字段"): patch_island schema.add_field produces validated preview
    let patch_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "patch_island",
        &json!({
            "island_id": "minimal_ledger",
            "summary": "新增报销单号字段",
            "ops": [
                {
                    "op": "schema.add_field",
                    "entity": "expense",
                    "field": "reimbursement_no",
                    "spec": { "field_type": "text", "required": false }
                }
            ]
        })
        .to_string(),
    );
    assert!(
        patch_out.ok,
        "patch_island failed: code={:?} payload={}",
        patch_out.error_code, patch_out.payload_json
    );
    assert_eq!(patch_out.side_effect, AgentToolSideEffect::SandboxPreview);
    let patch_payload: Value = serde_json::from_str(&patch_out.payload_json).unwrap();
    assert_eq!(patch_payload["dry_run"]["passed"].as_bool(), Some(true));
    let candidate_ir_json = match state
        .pending
        .remove(patch_out.preview_id.as_deref().unwrap())
    {
        Some(AgentPendingItem::SandboxPreview {
            candidate_ir_json, ..
        }) => candidate_ir_json,
        other => panic!("expected SandboxPreview, got {other:?}"),
    };
    let head_ir: IslandIr =
        serde_json::from_str(&storage.get_head_revision("minimal_ledger").unwrap().ir_json)
            .unwrap();
    let candidate_ir: IslandIr = serde_json::from_str(&candidate_ir_json).unwrap();
    assert!(candidate_ir.schema.entities["expense"]
        .fields
        .contains_key("reimbursement_no"));
    // Verify PatchOp::SchemaAddField applies cleanly via holm_ir directly as well.
    let direct_patch = PatchBundle {
        summary: "add field".to_string(),
        ops: vec![PatchOp::SchemaAddField {
            entity: "expense".to_string(),
            field: "reimbursement_no".to_string(),
            spec: FieldSpec {
                field_type: FieldType::Text,
                required: false,
                default: None,
                enum_values: None,
                min: None,
                max: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        }],
    };
    let applied = apply_patch_bundle(&head_ir, &direct_patch).expect("apply schema.add_field");
    assert!(applied.schema.entities["expense"]
        .fields
        .contains_key("reimbursement_no"));

    // Commit schema evolution and confirm writing the new field succeeds
    storage
        .commit_revision(
            "minimal_ledger",
            None,
            &candidate_ir_json,
            None,
            "新增报销单号字段",
            true,
            NOW_MS + 1_000,
        )
        .unwrap();
    let with_new_field = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "add_record",
        &json!({
            "island_id": "minimal_ledger",
            "entity": "expense",
            "fields": {
                "title": "高铁",
                "amount": 553.0,
                "category": "交通",
                "reimbursement_no": "#402"
            }
        })
        .to_string(),
    );
    assert!(with_new_field.ok);
}

// ---------------------------------------------------------------------------
// 9. TC-V050-AG-36 / 37: Smart Form Fill full pipeline
// ---------------------------------------------------------------------------

#[test]
fn tc_v050_ag_36_37_smart_form_estimation_manual_protection_enum_guard_and_offline() {
    let storage = HolmStorage::open_in_memory().expect("open memory storage");
    let entity = caffeine_entity_spec();

    // Seed preferences exceeding 150 est tokens + 1 disabled memory
    for i in 0..12 {
        storage
            .upsert_shaper_memory(
                None,
                MemoryCategory::FavoriteInstruction,
                &format_memory_key_slug(None, &format!("偏好规则{i}")),
                &format!("默认星巴克大杯冰拿铁不加糖偏好条目编号{i}"),
                true,
                NOW_MS + i,
            )
            .unwrap();
    }
    let disabled = storage
        .upsert_shaper_memory(
            None,
            MemoryCategory::StyleLayout,
            &format_memory_key_slug(None, "禁用规则"),
            "绝不应出现在上下文里的禁用记忆",
            false,
            NOW_MS + 100,
        )
        .unwrap();
    let memories = storage.list_shaper_memories(false).unwrap();
    assert!(memories.iter().all(|m| m.memory_id != disabled.memory_id));

    let mut current = BTreeMap::new();
    current.insert("drink".to_string(), json!("东方树叶乌龙茶 500ml"));

    let prompt_ctx = build_smart_form_prompt_context(
        "intake",
        &entity,
        SmartFormMode::CompleteEmpty,
        "补全空项",
        &current,
        &memories,
        NOW_MS,
        TZ_OFFSET_SECS,
    );
    assert!(prompt_ctx.contains("intake"));
    assert!(prompt_ctx.contains("东方树叶乌龙茶 500ml"));
    assert!(!prompt_ctx.contains("绝不应出现在上下文里"));
    let ctx_val: Value = serde_json::from_str(&prompt_ctx).unwrap();
    let joined_prefs = ctx_val["prefs"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        estimate_tokens(&joined_prefs) <= SMART_FORM_MEMORY_TOKEN_LIMIT,
        "smart form prefs exceeded {SMART_FORM_MEMORY_TOKEN_LIMIT} tokens"
    );

    // Model attempts to overwrite manual drink, gives unit number > max, uppercase enum,
    // plus an invalid enum adjustment chip and an out-of-range numeric chip.
    let raw_model_json = json!({
        "fields": {
            "drink": "错误覆写为美式",
            "caffeine_mg": "1200mg",
            "size": "GRANDE",
            "unknown_field": "drop me"
        },
        "estimated": ["caffeine_mg"],
        "notes": { "caffeine_mg": "按乌龙茶 500ml 常见含量估算" },
        "quick_adjustments": [
            { "field": "caffeine_mg", "label": "超量调整", "value": 9999 },
            { "field": "size", "label": "非法杯型", "value": "ultra_mega" },
            { "field": "size", "label": "大杯", "value": "grande" }
        ]
    })
    .to_string();

    let res = validate_and_merge_smart_form_fill(&entity, &current, &raw_model_json);
    assert!(!res.is_offline_fallback);
    // Manual value silently protected
    assert_eq!(
        res.fields.get("drink"),
        Some(&json!("东方树叶乌龙茶 500ml"))
    );
    assert_eq!(
        res.sources.get("drink"),
        Some(&SmartFormFieldSource::Manual)
    );
    // Estimated numeric unit stripped and clamped to schema max (1000.0)
    assert_eq!(res.fields.get("caffeine_mg"), Some(&json!(1000.0)));
    assert_eq!(
        res.sources.get("caffeine_mg"),
        Some(&SmartFormFieldSource::Estimated)
    );
    assert!(res.estimation_notes.contains_key("caffeine_mg"));
    // Case-insensitive enum normalized to canonical lowercase
    assert_eq!(res.fields.get("size"), Some(&json!("grande")));
    assert_eq!(
        res.sources.get("size"),
        Some(&SmartFormFieldSource::Extracted)
    );
    // Quick adjustments clamped / invalid enum dropped
    assert_eq!(res.quick_adjustments.len(), 2);
    assert_eq!(res.quick_adjustments[0].value, json!(1000.0));
    assert_eq!(res.quick_adjustments[1].value, json!("grande"));
    assert!(!res.diagnostics.is_empty());

    // Invalid enum value is rejected (never enters form state)
    let bad_enum = validate_and_merge_smart_form_fill(
        &entity,
        &BTreeMap::new(),
        &json!({ "fields": { "size": "ultra_mega", "caffeine_mg": "abc" } }).to_string(),
    );
    assert!(!bad_enum.fields.contains_key("size"));
    assert!(!bad_enum.fields.contains_key("caffeine_mg"));
    assert_eq!(bad_enum.diagnostics.len(), 2);

    // Offline fallback preserves manual value and marks is_offline_fallback = true
    let offline =
        extract_smart_form_offline("intake", &entity, &current, "120mg", NOW_MS, TZ_OFFSET_SECS);
    assert!(offline.is_offline_fallback);
    assert_eq!(
        offline.fields.get("drink"),
        Some(&json!("东方树叶乌龙茶 500ml"))
    );
    assert_eq!(
        offline.sources.get("drink"),
        Some(&SmartFormFieldSource::Manual)
    );
}

// ---------------------------------------------------------------------------
// 10. TC-V050-AG-02 / 03 / 05 / 20: SQLite v7 persistence, reminders, cascade,
//     GC protection of unbound chat images, and 0 oplog pollution
// ---------------------------------------------------------------------------

#[test]
fn tc_v050_ag_02_03_05_20_sqlite_v7_sessions_todos_reminders_cascade_gc_and_zero_oplog() {
    assert_eq!(SCHEMA_VERSION, 8);
    let dir = TempDirGuard::new("holm-ws5-v7-lifecycle");
    let db_path = dir.path.join("holm.sqlite");

    let (sess_id, att_id, island_todo_id, island_rem_id, global_rem_id);
    {
        let storage = HolmStorage::open(&db_path).expect("open sqlite v7");
        seed_three_islands(&storage);
        let oplog_start = storage.list_oplog("creative_studio", false).unwrap().len();
        let root = storage.attachments_root().unwrap().to_path_buf();

        // Store an unbound media attachment referenced ONLY by an active agent message.
        let img = minimal_jpeg();
        let att_meta = storage
            .store_media_attachment_files(&root, &img, &img, 128, 128, NOW_MS)
            .expect("store attachment");
        att_id = att_meta.attachment_id;

        let sess = storage
            .create_agent_session(Some("creative_studio"), "设计评审会话", NOW_MS)
            .expect("create session");
        sess_id = sess.session_id;

        // Base64 URI in ui_meta_json must be refused.
        let bad_meta = storage.append_agent_message(NewAgentMessage {
            session_id: &sess_id,
            role: "user",
            content_text: "bad",
            tool_calls_json: None,
            tool_call_id: None,
            tool_name: None,
            ui_meta_json: Some(r#"{"img":"data:image/jpeg;base64,AAAA"}"#),
            created_at: NOW_MS + 1,
        });
        assert!(bad_meta.is_err());

        let meta_json = json!({ "attachment_id": att_id }).to_string();
        storage
            .append_agent_message(NewAgentMessage {
                session_id: &sess_id,
                role: "user",
                content_text: "看看这张配色草图",
                tool_calls_json: None,
                tool_call_id: None,
                tool_name: None,
                ui_meta_json: Some(&meta_json),
                created_at: NOW_MS + 2,
            })
            .expect("append user msg");

        let mut state = AgentToolState::new();
        let ctx = default_ctx(Some("creative_studio"));

        // Todo bound to creative_studio
        let todo_out = dispatch_agent_tool(
            &storage,
            &mut state,
            &ctx,
            "create_todo",
            &json!({ "title": "整理视觉规范", "island_id": "creative_studio" }).to_string(),
        );
        assert!(todo_out.ok);
        island_todo_id = serde_json::from_str::<Value>(&todo_out.payload_json).unwrap()["todo_id"]
            .as_str()
            .unwrap()
            .to_string();

        // Past reminder rejected
        let past_out = dispatch_agent_tool(
            &storage,
            &mut state,
            &ctx,
            "schedule_reminder",
            &json!({ "title": "已过期", "trigger_at": NOW_MS - 1_000 }).to_string(),
        );
        assert!(!past_out.ok);
        assert_eq!(past_out.error_code.as_deref(), Some("PAST_TIME"));

        // Island-scoped & global reminders with holm.rem.agent.* prefix
        let isl_rem_out = dispatch_agent_tool(
            &storage,
            &mut state,
            &ctx,
            "schedule_reminder",
            &json!({
                "title": "评审配色",
                "island_id": "creative_studio",
                "trigger_at": NOW_MS + 3_600_000
            })
            .to_string(),
        );
        assert!(isl_rem_out.ok);
        let isl_rem_val: Value = serde_json::from_str(&isl_rem_out.payload_json).unwrap();
        island_rem_id = isl_rem_val["reminder_id"].as_str().unwrap().to_string();
        assert!(isl_rem_val["identifier"]
            .as_str()
            .unwrap()
            .starts_with(AGENT_REMINDER_IDENTIFIER_PREFIX));

        let glb_rem_out = dispatch_agent_tool(
            &storage,
            &mut state,
            &ctx,
            "schedule_reminder",
            &json!({
                "title": "喝水休息",
                "trigger_at": NOW_MS + 7_200_000
            })
            .to_string(),
        );
        assert!(glb_rem_out.ok);
        let glb_rem_val: Value = serde_json::from_str(&glb_rem_out.payload_json).unwrap();
        global_rem_id = glb_rem_val["reminder_id"].as_str().unwrap().to_string();
        assert_eq!(glb_rem_val["island_id"].as_str(), Some("__global__"));
        assert_eq!(glb_rem_val["deep_link_url"].as_str(), Some("holm://todos"));

        // Undo cancels a temporary reminder and removes it from compute_reminder_schedule
        let temp_rem = dispatch_agent_tool(
            &storage,
            &mut state,
            &ctx,
            "schedule_reminder",
            &json!({ "title": "临时提醒", "trigger_at": NOW_MS + 1_800_000 }).to_string(),
        );
        let temp_rem_id = serde_json::from_str::<Value>(&temp_rem.payload_json).unwrap()
            ["reminder_id"]
            .as_str()
            .unwrap()
            .to_string();
        let before_undo_sched = compute_reminder_schedule(&storage, NOW_MS, TZ_OFFSET_SECS, 7)
            .expect("schedule before undo");
        assert!(before_undo_sched
            .iter()
            .any(|r| r.identifier == format!("{AGENT_REMINDER_IDENTIFIER_PREFIX}{temp_rem_id}")));
        assert!(undo_agent_action(
            &storage,
            &mut state,
            temp_rem.undo_token.as_deref().unwrap(),
            NOW_MS + 10
        )
        .unwrap());
        let after_undo_sched = compute_reminder_schedule(&storage, NOW_MS, TZ_OFFSET_SECS, 7)
            .expect("schedule after undo");
        assert!(after_undo_sched
            .iter()
            .all(|r| r.identifier != format!("{AGENT_REMINDER_IDENTIFIER_PREFIX}{temp_rem_id}")));

        // Zero oplog pollution from all local v7 writes
        assert_eq!(
            storage.list_oplog("creative_studio", false).unwrap().len(),
            oplog_start
        );
    }

    // Reopen real SQLite file to verify persistence across restarts
    let storage = HolmStorage::open(&db_path).expect("reopen sqlite v7");
    let root = storage.attachments_root().unwrap().to_path_buf();
    assert_eq!(
        storage
            .get_active_agent_session(Some("creative_studio"))
            .unwrap()
            .unwrap()
            .session_id,
        sess_id
    );
    assert_eq!(storage.list_agent_messages(&sess_id).unwrap().len(), 1);

    let sched = compute_reminder_schedule(&storage, NOW_MS, TZ_OFFSET_SECS, 7).unwrap();
    let glb_proj = sched
        .iter()
        .find(|r| r.reminder_id == global_rem_id)
        .expect("global reminder projected");
    assert_eq!(glb_proj.island_id, GLOBAL_REMINDER_SCOPE_ID);
    assert_eq!(glb_proj.deep_link_url, "holm://todos");

    // GC after 7-day grace protects the unbound attachment referenced by active agent message
    let after_grace = NOW_MS + ATTACHMENT_GC_GRACE_MS + 60_000;
    let gc_protected = storage
        .gc_orphan_attachments(&root, after_grace, ATTACHMENT_GC_GRACE_MS)
        .expect("gc while protected");
    assert_eq!(gc_protected.removed_metadata, 0);
    assert!(storage.get_media_attachment(&att_id).unwrap().is_some());

    // Delete island (Path 1: delete_island_with_orphans) -> cascade session/messages,
    // preserve todo & reminder with island_id = NULL, and re-project reminder as __global__.
    let oplog_pre_del = storage.list_oplog("creative_studio", false).unwrap().len();
    assert!(
        storage
            .delete_island_with_orphans("creative_studio", NOW_MS + 5_000)
            .unwrap()
            .deleted
    );
    assert!(storage.get_agent_session(&sess_id).unwrap().is_none());
    assert!(storage.list_agent_messages(&sess_id).unwrap().is_empty());
    assert_eq!(
        storage
            .get_agent_todo(&island_todo_id)
            .unwrap()
            .unwrap()
            .island_id,
        None
    );
    assert_eq!(
        storage
            .get_agent_one_shot_reminder(&island_rem_id)
            .unwrap()
            .unwrap()
            .island_id,
        None
    );
    let sched_after_del = compute_reminder_schedule(&storage, NOW_MS, TZ_OFFSET_SECS, 7).unwrap();
    let re_projected = sched_after_del
        .iter()
        .find(|r| r.reminder_id == island_rem_id)
        .expect("reminder survives island deletion");
    assert_eq!(re_projected.island_id, GLOBAL_REMINDER_SCOPE_ID);
    assert_eq!(re_projected.deep_link_url, "holm://todos");
    // Only the single island_delete tombstone hits oplog (0 pollution from v7 cascade).
    assert_eq!(
        storage.list_oplog("creative_studio", false).unwrap().len(),
        oplog_pre_del + 1
    );

    // Now that the session & message were cascaded, GC safely removes the orphaned image.
    let gc_removed = storage
        .gc_orphan_attachments(&root, after_grace, ATTACHMENT_GC_GRACE_MS)
        .expect("gc after cascade");
    assert_eq!(gc_removed.removed_metadata, 1);
    assert!(storage.get_media_attachment(&att_id).unwrap().is_none());

    // Verify Path 2 (sync_transaction::delete_island_rows_with_orphans) on caffeine_radar
    let s2 = storage
        .create_agent_session(Some("caffeine_radar"), "咖啡会话", NOW_MS + 6_000)
        .unwrap();
    storage
        .append_agent_message(NewAgentMessage {
            session_id: &s2.session_id,
            role: "user",
            content_text: "hi",
            tool_calls_json: None,
            tool_call_id: None,
            tool_name: None,
            ui_meta_json: None,
            created_at: NOW_MS + 6_001,
        })
        .unwrap();
    let t2 = storage
        .create_agent_todo("买滤纸", None, Some("caffeine_radar"), None, NOW_MS + 6_002)
        .unwrap();
    let r2 = storage
        .create_agent_one_shot_reminder(
            "换豆子",
            Some("caffeine_radar"),
            NOW_MS + 9_000_000,
            NOW_MS + 6_003,
        )
        .unwrap();
    let out2: holm_storage::DeleteIslandOutcome = storage
        .sync_transaction::<_, holm_storage::StorageError, _>(|tx| {
            tx.delete_island_rows_with_orphans("caffeine_radar")
        })
        .unwrap();
    assert!(out2.deleted);
    assert!(storage.get_agent_session(&s2.session_id).unwrap().is_none());
    assert!(storage
        .list_agent_messages(&s2.session_id)
        .unwrap()
        .is_empty());
    assert_eq!(
        storage
            .get_agent_todo(&t2.todo_id)
            .unwrap()
            .unwrap()
            .island_id,
        None
    );
    assert_eq!(
        storage
            .get_agent_one_shot_reminder(&r2.reminder_id)
            .unwrap()
            .unwrap()
            .island_id,
        None
    );
}

// ---------------------------------------------------------------------------
// 11. TC-V050-AG-04 / 13 / 14: Security red lines (slug, traversal, symlinks)
// ---------------------------------------------------------------------------

#[test]
fn tc_v050_ag_04_13_14_memory_slug_safety_and_export_sync_path_security() {
    let storage = HolmStorage::open_in_memory().expect("open memory storage");
    seed_three_islands(&storage);
    let mut state = AgentToolState::new();
    let ctx = default_ctx(Some("creative_studio"));

    // Digit-heavy 48-char island ID + digit-heavy content must NEVER produce 8 consecutive digits
    let numeric_island_id = "123456789012345678901234567890123456789012345678";
    let slug = format_memory_key_slug(Some(&format!("island:{numeric_island_id}")), "偏好355ml");
    assert_eq!(slug.len(), 23);
    assert!(slug.starts_with("i:"));
    assert!(
        slug.bytes().all(|b| !b.is_ascii_digit()),
        "slug must contain zero digits: {slug}"
    );
    validate_memory_input(&slug, "偏好355ml").unwrap();

    // Sensitive content blocked by PRIVACY_GUARD
    for secret in [
        "我的密钥是 sk-1234567890abcdef",
        "联系我 user@example.com",
        "订单号 12345678 记得核对",
    ] {
        let out = dispatch_agent_tool(
            &storage,
            &mut state,
            &ctx,
            "save_memory",
            &json!({ "category": "favorite_instruction", "content": secret }).to_string(),
        );
        assert!(!out.ok, "expected PRIVACY_GUARD rejection for '{secret}'");
        assert_eq!(out.error_code.as_deref(), Some("PRIVACY_GUARD"));
    }

    // Valid save -> list -> forget -> undo roundtrip
    let saved = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "save_memory",
        &json!({
            "category": "style_layout",
            "content": "卡片尽量紧凑",
            "scope": format!("island:{numeric_island_id}")
        })
        .to_string(),
    );
    assert!(saved.ok);
    let mem_id = serde_json::from_str::<Value>(&saved.payload_json).unwrap()["memory_id"]
        .as_str()
        .unwrap()
        .to_string();
    let listed = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "list_memories",
        &json!({ "scope": format!("island:{numeric_island_id}") }).to_string(),
    );
    assert!(listed.ok);
    assert_eq!(
        serde_json::from_str::<Value>(&listed.payload_json).unwrap()["memories"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let forgotten = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "forget_memory",
        &json!({ "memory_id": mem_id }).to_string(),
    );
    assert!(forgotten.ok);
    assert!(storage.list_shaper_memories(false).unwrap().is_empty());
    assert!(undo_agent_action(
        &storage,
        &mut state,
        forgotten.undo_token.as_deref().unwrap(),
        NOW_MS + 100
    )
    .unwrap());
    assert_eq!(storage.list_shaper_memories(false).unwrap().len(), 1);

    // export_html & sync_markdown: mobile file-picker platforms forbid model-supplied paths
    let mut mobile_ctx = ctx.clone();
    mobile_ctx.platform_uses_file_picker = true;
    let mobile_html = dispatch_agent_tool(
        &storage,
        &mut state,
        &mobile_ctx,
        "export_html",
        &json!({ "island_id": "creative_studio", "output_path": "/etc/passwd.html" }).to_string(),
    );
    assert!(!mobile_html.ok);
    assert_eq!(mobile_html.error_code.as_deref(), Some("PATH_DISALLOWED"));

    let mobile_md = dispatch_agent_tool(
        &storage,
        &mut state,
        &mobile_ctx,
        "sync_markdown",
        &json!({
            "island_id": "minimal_ledger",
            "direction": "bidirectional",
            "folder_path": "/tmp/../evil"
        })
        .to_string(),
    );
    assert!(!mobile_md.ok);
    assert_eq!(mobile_md.error_code.as_deref(), Some("PATH_DISALLOWED"));

    // Multi-entity island requires explicit entity; single-entity auto-infers & defaults skip
    let missing_entity = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "sync_markdown",
        &json!({ "island_id": "creative_studio", "direction": "bidirectional" }).to_string(),
    );
    assert!(!missing_entity.ok);
    assert_eq!(
        missing_entity.error_code.as_deref(),
        Some("ENTITY_REQUIRED")
    );

    let inferred = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "sync_markdown",
        &json!({ "island_id": "minimal_ledger", "direction": "bidirectional" }).to_string(),
    );
    assert!(inferred.ok);
    let inf_val: Value = serde_json::from_str(&inferred.payload_json).unwrap();
    assert_eq!(inf_val["entity"].as_str(), Some("expense"));
    assert_eq!(inf_val["policy"].as_str(), Some("skip"));

    let bad_policy = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "sync_markdown",
        &json!({ "island_id": "minimal_ledger", "direction": "bidirectional", "policy": "nuke_all" }).to_string(),
    );
    assert!(!bad_policy.ok);
    assert_eq!(bad_policy.error_code.as_deref(), Some("INVALID_ARG"));

    // Real filesystem markdown_interop security: traversal, symlink root/file, unrelated notes
    let dir = TempDirGuard::new("holm-ws5-md-sec");
    let sync_root = dir.path.join("notes");
    let outside = dir.path.join("outside");
    std::fs::create_dir_all(&sync_root).unwrap();
    std::fs::create_dir_all(&outside).unwrap();

    let unrelated_path = sync_root.join("unrelated_diary.md");
    let unrelated_content = "# 个人随笔\n\n不要动我这篇笔记。\n";
    std::fs::write(&unrelated_path, unrelated_content).unwrap();

    let ir: IslandIr = serde_json::from_value(minimal_ledger_ir(None)).unwrap();
    let spec = &ir.schema.entities["expense"];
    let mut fields = BTreeMap::new();
    fields.insert("title".to_string(), json!("午餐"));
    fields.insert("amount".to_string(), json!(35.0));
    fields.insert("category".to_string(), json!("餐饮"));
    let rec = SyncRecordData {
        record_id: "rec_md_1".to_string(),
        updated_at: NOW_MS,
        fields,
    };

    // Valid export & bidirectional sync preserve unrelated_diary.md untouched
    let exp = export_records_to_markdown_folder(
        &sync_root,
        "minimal_ledger",
        "expense",
        spec,
        std::slice::from_ref(&rec),
        NOW_MS,
    )
    .expect("export md");
    assert_eq!(exp.exported_count, 1);
    let sync_out = sync_markdown_folder(
        &sync_root,
        "minimal_ledger",
        "expense",
        spec,
        &[rec],
        MarkdownConflictPolicy::Skip,
        NOW_MS + 100,
    )
    .expect("sync md");
    assert!(sync_out.report.conflict_paths.is_empty());
    assert_eq!(
        std::fs::read_to_string(&unrelated_path).unwrap(),
        unrelated_content
    );

    // Traversal root rejected
    let traversal_root = sync_root.join("..").join("outside");
    let trav_err = export_records_to_markdown_folder(
        &traversal_root,
        "minimal_ledger",
        "expense",
        spec,
        &[],
        NOW_MS,
    )
    .unwrap_err();
    assert!(matches!(trav_err, MarkdownError::PathTraversal { .. }));

    // Symlink root & symlink child file rejected
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let sym_root = dir.path.join("sym_notes");
        symlink(&outside, &sym_root).unwrap();
        let sym_root_err = export_records_to_markdown_folder(
            &sym_root,
            "minimal_ledger",
            "expense",
            spec,
            &[],
            NOW_MS,
        )
        .unwrap_err();
        assert!(matches!(
            sym_root_err,
            MarkdownError::SymlinkRejected { .. }
        ));

        let secret_file = outside.join("secret.md");
        std::fs::write(&secret_file, "# secret\n").unwrap();
        let embedded_link = sync_root.join("escape.md");
        symlink(&secret_file, &embedded_link).unwrap();
        let sym_file_err = sync_markdown_folder(
            &sync_root,
            "minimal_ledger",
            "expense",
            spec,
            &[],
            MarkdownConflictPolicy::Skip,
            NOW_MS,
        )
        .unwrap_err();
        assert!(matches!(
            sym_file_err,
            MarkdownError::SymlinkRejected { .. }
        ));
    }
}
