use holm_agent_bridge::{
    collect_other_islands_catalog, estimate_tokens, pack_other_islands_catalog_block,
    wants_cross_island, ShapeMode, ShapeRequest, ShapeStep, ShaperSessionStore,
    CROSS_ISLAND_SYNTAX_HINT, OTHER_ISLANDS_CATALOG_HEADER, OTHER_ISLANDS_CATALOG_TOKEN_LIMIT,
    SHAPER_PROMPT_TOKEN_BASELINE, SHAPER_SYSTEM_PROMPT,
};
use holm_storage::{HolmStorage, IndexSlotBinding};
use serde_json::json;

const NOW_MS: i64 = 1_766_000_000_000;
const TZ_OFFSET_SECS: i32 = 8 * 3600;
const SECRET_RECORD_TOKEN: &str = "SECRET_ESPRESSO_987654";

fn open_multi_island_storage() -> HolmStorage {
    let storage = HolmStorage::open_in_memory().expect("open in-memory storage");
    storage
        .install_deterministic_seed(
            "caffeine_tracker",
            "咖啡因追踪",
            include_str!("../../../seeds/caffeine_tracker.json"),
            "seed",
            NOW_MS - 30_000,
        )
        .expect("install caffeine seed");
    storage
        .install_deterministic_seed(
            "daily_ledger",
            "极简记账",
            include_str!("../../../seeds/daily_ledger.json"),
            "seed",
            NOW_MS - 20_000,
        )
        .expect("install ledger seed");
    storage
        .install_deterministic_seed(
            "habit_pulse",
            "习惯脉搏",
            include_str!("../../../seeds/habit_pulse.json"),
            "seed",
            NOW_MS - 10_000,
        )
        .expect("install habit seed");

    // Seed a real private user record that MUST NEVER appear in any prompt/catalog.
    let mut payload = std::collections::BTreeMap::new();
    payload.insert("drink".to_string(), json!(SECRET_RECORD_TOKEN));
    payload.insert("mg".to_string(), json!(180));
    payload.insert("logged_at".to_string(), json!(NOW_MS - 5_000));
    let _ = storage
        .insert_record(
            "caffeine_tracker",
            "entry",
            NOW_MS - 5_000,
            payload,
            &IndexSlotBinding::empty(),
            NOW_MS - 5_000,
        )
        .expect("insert secret caffeine record");
    storage
}

#[test]
fn other_islands_catalog_is_schema_only_zero_pii_and_excludes_self() {
    let storage = open_multi_island_storage();
    let entries =
        collect_other_islands_catalog(&storage, Some("daily_ledger")).expect("collect catalog");
    assert_eq!(entries.len(), 2);
    assert!(entries.iter().all(|e| e.island_id != "daily_ledger"));
    assert!(entries.iter().any(|e| e.island_id == "caffeine_tracker"));
    assert!(entries.iter().any(|e| e.island_id == "habit_pulse"));

    let (block, included) = pack_other_islands_catalog_block(&entries, true);
    assert_eq!(included, 2);
    assert!(block.starts_with(OTHER_ISLANDS_CATALOG_HEADER));
    assert!(block.contains(CROSS_ISLAND_SYNTAX_HINT));
    assert!(block.contains("caffeine_tracker"));
    assert!(block.contains("咖啡因追踪"));
    assert!(
        !block.contains(SECRET_RECORD_TOKEN),
        "private record value leaked into cross-island catalog!"
    );
    assert!(
        estimate_tokens(&block) <= OTHER_ISLANDS_CATALOG_TOKEN_LIMIT,
        "catalog block exceeded token cap: {} > {}",
        estimate_tokens(&block),
        OTHER_ISLANDS_CATALOG_TOKEN_LIMIT
    );
    assert!(
        estimate_tokens(SHAPER_SYSTEM_PROMPT) <= SHAPER_PROMPT_TOKEN_BASELINE,
        "SHAPER_SYSTEM_PROMPT exceeded baseline"
    );
}

#[test]
fn patch_and_create_prompts_inject_catalog_and_preserve_on_refine() {
    let storage = open_multi_island_storage();
    let session_store = ShaperSessionStore::new();

    // 1. PatchIsland mentioning another island by name gets exact IDs + syntax hint.
    let step = session_store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::PatchIsland {
                    island_id: "daily_ledger".to_string(),
                    selected_ir_node_id: None,
                },
                instruction: "把咖啡因追踪和极简记账联动，加一个跳转按钮".to_string(),
            },
        )
        .expect("begin patch shape");
    let ShapeStep::NeedLlm {
        session_id,
        system_prompt,
        user_prompt,
        ..
    } = step
    else {
        panic!("expected NeedLlm");
    };
    assert!(estimate_tokens(&system_prompt) <= SHAPER_PROMPT_TOKEN_BASELINE);
    assert!(system_prompt.contains("source_island_id"));
    assert!(system_prompt.contains("navigate_island"));
    assert!(system_prompt.contains("insert_cross_island_record"));
    assert!(system_prompt.contains("dispatch_island_action"));
    assert!(!system_prompt.contains("跨应用"));
    assert!(user_prompt.contains(OTHER_ISLANDS_CATALOG_HEADER));
    assert!(user_prompt.contains("caffeine_tracker"));
    assert!(user_prompt.contains("navigate_island"));
    assert!(user_prompt.contains("source_island_id"));
    assert!(user_prompt.contains("insert_cross_island_record"));
    assert!(!user_prompt.contains(SECRET_RECORD_TOKEN));

    // Step with a valid cross-island patch adding a link button to caffeine_tracker.
    let patch_json = json!({
        "kind": "patch",
        "summary": "添加跳转到咖啡因追踪的按钮",
        "ops": [
            {
                "op": "action.upsert",
                "action_id": "open_caffeine",
                "def": {
                    "steps": [
                        {
                            "op": "navigate_island",
                            "target_island_id": "caffeine_tracker",
                            "view_id": "home"
                        }
                    ]
                }
            }
        ]
    });
    let preview = session_store
        .step_shape(
            &storage,
            &session_id,
            &patch_json.to_string(),
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("step_shape with cross-island navigate");
    assert!(
        matches!(preview, ShapeStep::ReadyForPreview { .. }),
        "expected ReadyForPreview, got {preview:?}"
    );

    // 2. Refine round preserves the read-only catalog block.
    let refine = session_store
        .refine_shape(&session_id, "再补充一个习惯脉搏的跳转入口", None)
        .expect("refine_shape");
    let ShapeStep::NeedLlm {
        user_prompt: refine_prompt,
        ..
    } = refine
    else {
        panic!("expected NeedLlm on refine");
    };
    assert!(refine_prompt.contains(OTHER_ISLANDS_CATALOG_HEADER));
    assert!(refine_prompt.contains("habit_pulse"));
    assert!(!refine_prompt.contains(SECRET_RECORD_TOKEN));

    // 3. CreateIsland mode always includes active islands + cross-island syntax hint.
    let create = session_store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::CreateIsland,
                instruction: "新建跨岛今日总览，汇总各岛今日状态".to_string(),
            },
        )
        .expect("begin create shape");
    let ShapeStep::NeedLlm {
        user_prompt: create_prompt,
        ..
    } = create
    else {
        panic!("expected NeedLlm on create");
    };
    assert!(create_prompt.contains("caffeine_tracker"));
    assert!(create_prompt.contains("daily_ledger"));
    assert!(create_prompt.contains("habit_pulse"));
    assert!(create_prompt.contains("source_island_id"));
    assert!(!create_prompt.contains(SECRET_RECORD_TOKEN));
}

#[test]
fn wants_cross_island_detects_keywords_and_other_island_names() {
    let storage = open_multi_island_storage();
    let entries =
        collect_other_islands_catalog(&storage, Some("daily_ledger")).expect("collect catalog");
    assert!(wants_cross_island("帮我把咖啡因追踪的数据引过来", &entries));
    assert!(wants_cross_island("新增跨岛联动指标卡", &entries));
    assert!(wants_cross_island(
        "Build a cross-island overview",
        &entries
    ));
    assert!(!wants_cross_island("把标题字号调大一点", &entries));
}
