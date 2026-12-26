//! Item120 / N6 (P1) regression: cross-island "today overview" must read REAL source-island
//! records through `source_island_id` queries plus `navigate_island` entry actions. Candidates
//! that only build local mirror entities are deterministically diagnosed (gate 2) and rejected
//! before `ReadyForPreview`; no island is written and no pending commit survives.

use std::collections::BTreeMap;

use holm_agent_bridge::context::{
    wants_cross_island_navigation, wants_cross_island_overview, CROSS_ISLAND_OVERVIEW_GUIDE,
};
use holm_agent_bridge::{
    ShapeMode, ShapeRequest, ShapeStep, ShaperSessionStore, OTHER_ISLANDS_CATALOG_HEADER,
};
use holm_runtime::FlatNodeKind;
use holm_storage::{HolmStorage, IndexSlotBinding};
use serde_json::{json, Value};

const NOW_MS: i64 = 1_766_000_000_000;
const TZ_OFFSET_SECS: i32 = 8 * 3600;
const SOURCE_TITLE: &str = "青禾食堂";
const SOURCE_CATEGORY: &str = "餐饮";

/// Three real islands + one today transaction in `daily_ledger` (the N6 source record).
fn open_overview_storage() -> HolmStorage {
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

    let mut payload = BTreeMap::new();
    payload.insert("title".to_string(), json!(SOURCE_TITLE));
    payload.insert("amount".to_string(), json!(41));
    payload.insert("kind".to_string(), json!("expense"));
    payload.insert("category".to_string(), json!(SOURCE_CATEGORY));
    payload.insert("spent_at".to_string(), json!(NOW_MS));
    storage
        .insert_record(
            "daily_ledger",
            "transaction",
            NOW_MS,
            payload,
            &IndexSlotBinding {
                ts_1: Some("spent_at".to_string()),
                num_1: Some("amount".to_string()),
                text_1: Some("category".to_string()),
            },
            NOW_MS,
        )
        .expect("insert real today ledger record");
    storage
}

fn begin_create(store: &ShaperSessionStore, storage: &HolmStorage, instruction: &str) -> String {
    let step = store
        .begin_shape(
            storage,
            ShapeRequest {
                mode: ShapeMode::CreateIsland,
                instruction: instruction.to_string(),
            },
        )
        .expect("begin_shape");
    match step {
        ShapeStep::NeedLlm { session_id, .. } => session_id,
        other => panic!("expected NeedLlm, got {other:?}"),
    }
}

/// Builds the overview candidate.
///
/// `source_query=false` reproduces the N6 defect: a locally declared mirror entity queried
/// without `source_island_id`. `navigate` adds a catalog-target `navigate_island` step.
fn overview_ir(source_query: bool, navigate: bool) -> Value {
    let (schema, query) = if source_query {
        // Cross-island queries bypass the local entity schema check; the new island needs no
        // mirror schema at all.
        (
            json!({ "entities": {} }),
            json!({
                "ledger_today": {
                    "source_island_id": "daily_ledger",
                    "entity": "transaction",
                    "filter": "is_today(spent_at)",
                    "compute": {
                        "title": "title",
                        "category": "category",
                        "amount": "amount"
                    },
                    "limit": 20
                }
            }),
        )
    } else {
        (
            json!({
                "entities": {
                    "ledger_tx": {
                        "fields": {
                            "title": {"field_type": "text", "required": true},
                            "amount": {"field_type": "number", "required": true, "min": 0.01},
                            "category": {
                                "field_type": "enum",
                                "required": false,
                                "enum_values": ["餐饮", "交通", "购物"]
                            },
                            "spent_at": {"field_type": "timestamp", "required": true}
                        }
                    }
                }
            }),
            json!({
                "ledger_today": {
                    "entity": "ledger_tx",
                    "filter": "is_today(spent_at)",
                    "limit": 8
                }
            }),
        )
    };

    let actions = if navigate {
        json!({
            "open_ledger": {
                "steps": [
                    {"op": "navigate_island", "target_island_id": "daily_ledger", "view_id": "home"}
                ]
            }
        })
    } else {
        json!({})
    };

    json!({
        "kind": "create_island",
        "ir_version": "0.5",
        "meta": {
            "island_id": "n6_cross_today_overview",
            "name": "跨岛今日总览",
            "icon": "island",
            "accent": "indigo"
        },
        "schema": schema,
        "queries": query,
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "跨岛今日总览",
                "children": [
                    {
                        "id": "ledger_list",
                        "type": "list",
                        "data": "queries.ledger_today",
                        "item_template": {
                            "id": "ledger_row",
                            "type": "record_row",
                            "title": "{{title}}",
                            "subtitle": "{{category}} · {{amount}}"
                        },
                        "empty_state": {
                            "id": "ledger_empty",
                            "type": "empty_state",
                            "title": "今天还没有记账"
                        }
                    }
                ]
            }
        },
        "actions": actions
    })
}

fn plain_notes_ir() -> Value {
    json!({
        "kind": "create_island",
        "ir_version": "0.5",
        "meta": {
            "island_id": "n6_plain_notes",
            "name": "读书笔记",
            "icon": "book",
            "accent": "teal"
        },
        "schema": {
            "entities": {
                "note": {
                    "fields": {
                        "title": {"field_type": "text", "required": true},
                        "excerpt": {"field_type": "text", "required": false}
                    }
                }
            }
        },
        "queries": {"note_list": {"entity": "note", "limit": 20}},
        "views": {
            "home": {
                "id": "notes_page",
                "type": "page",
                "title": "读书笔记",
                "children": [
                    {
                        "id": "note_list",
                        "type": "list",
                        "data": "queries.note_list",
                        "item_template": {
                            "id": "note_row",
                            "type": "record_row",
                            "title": "{{title}}",
                            "subtitle": "{{excerpt}}"
                        },
                        "empty_state": {
                            "id": "note_empty",
                            "type": "empty_state",
                            "title": "还没有笔记"
                        }
                    }
                ]
            }
        },
        "actions": {}
    })
}

#[test]
fn overview_begin_prompt_carries_catalog_and_no_mirror_guide_without_record_values() {
    let storage = open_overview_storage();
    let store = ShaperSessionStore::new();

    for instruction in [
        "新建跨岛今日总览，汇总各岛今日状态，提供一键跳转入口",
        "Create a cross-island Today Overview summarizing every island with quick jump buttons",
    ] {
        let step = store
            .begin_shape(
                &storage,
                ShapeRequest {
                    mode: ShapeMode::CreateIsland,
                    instruction: instruction.to_string(),
                },
            )
            .expect("begin overview shape");
        let ShapeStep::NeedLlm { user_prompt, .. } = step else {
            panic!("expected NeedLlm for {instruction}");
        };
        // Real schema-only catalog IDs/names are present.
        assert!(user_prompt.contains(OTHER_ISLANDS_CATALOG_HEADER));
        assert!(user_prompt.contains("daily_ledger"));
        assert!(user_prompt.contains("caffeine_tracker"));
        assert!(user_prompt.contains("habit_pulse"));
        // Explicit no-mirror / must-source guide.
        assert!(
            user_prompt.contains(CROSS_ISLAND_OVERVIEW_GUIDE),
            "guide block missing from prompt for {instruction}"
        );
        assert!(user_prompt.contains("source_island_id"));
        assert!(user_prompt.contains("navigate_island"));
        assert!(user_prompt.contains("本地镜像"));
        // Catalog + guide are schema/intent only: no real record value may leak.
        assert!(!user_prompt.contains(SOURCE_TITLE));
        assert!(!user_prompt.contains(SOURCE_CATEGORY));
    }
}

#[test]
fn mirror_only_candidate_is_rejected_with_both_codes_no_write_and_heal_keeps_guide() {
    let storage = open_overview_storage();
    let store = ShaperSessionStore::new();
    let sid = begin_create(
        &store,
        &storage,
        "新建跨岛今日总览，汇总各岛今日状态，提供一键跳转入口",
    );

    let traced = store
        .step_shape_with_trace(
            &storage,
            &sid,
            &overview_ir(false, false).to_string(),
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("step mirror candidate");

    let codes: Vec<String> = traced
        .trace
        .diagnostics
        .iter()
        .map(|d| d.code.clone())
        .collect();
    assert!(
        codes.contains(&"cross_island_overview_requires_source_query".to_string()),
        "expected source-query code, got {codes:?}"
    );
    assert!(
        codes.contains(&"cross_island_overview_requires_navigation".to_string()),
        "expected navigation code, got {codes:?}"
    );
    for diag in &traced.trace.diagnostics {
        assert_eq!(diag.gate, 2, "N6 guard diagnostics must be gate 2");
        assert!(diag.hint.contains("source_island_id"));
        assert!(diag.hint.contains("镜像"));
    }

    // First failure schedules attempt 2 with a heal prompt that retains the original guide.
    match traced.step {
        ShapeStep::NeedLlm {
            attempt,
            user_prompt: heal_prompt,
            ..
        } => {
            assert_eq!(attempt, 2);
            assert!(heal_prompt.contains(CROSS_ISLAND_OVERVIEW_GUIDE));
        }
        other => panic!("expected NeedLlm(attempt=2) heal, got {other:?}"),
    }

    // No new island was written and no commit can proceed while the round is in flight.
    assert_eq!(storage.list_islands().expect("list").len(), 3);
    assert!(storage
        .get_island("n6_cross_today_overview")
        .expect("query")
        .is_none());
    assert!(store.commit_shape(&storage, &sid, NOW_MS).is_err());
}

#[test]
fn source_query_without_navigation_only_requires_navigation() {
    let storage = open_overview_storage();
    let store = ShaperSessionStore::new();
    let sid = begin_create(&store, &storage, "跨岛今日总览，一键跳转到各岛");

    let traced = store
        .step_shape_with_trace(
            &storage,
            &sid,
            &overview_ir(true, false).to_string(),
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("step source-only candidate");
    let codes: Vec<String> = traced
        .trace
        .diagnostics
        .iter()
        .map(|d| d.code.clone())
        .collect();
    assert_eq!(
        codes,
        vec!["cross_island_overview_requires_navigation".to_string()],
        "source query satisfies source rule; only navigation may remain, got {codes:?}"
    );
}

#[test]
fn mirror_with_navigation_only_requires_source_query() {
    let storage = open_overview_storage();
    let store = ShaperSessionStore::new();
    let sid = begin_create(&store, &storage, "跨岛今日总览，汇总并提供跳转入口");

    let traced = store
        .step_shape_with_trace(
            &storage,
            &sid,
            &overview_ir(false, true).to_string(),
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("step mirror+nav candidate");
    let codes: Vec<String> = traced
        .trace
        .diagnostics
        .iter()
        .map(|d| d.code.clone())
        .collect();
    assert_eq!(
        codes,
        vec!["cross_island_overview_requires_source_query".to_string()],
        "navigation satisfies nav rule; only source query may remain, got {codes:?}"
    );
}

#[test]
fn compliant_cross_island_overview_passes_and_arena_shows_real_today_record() {
    let storage = open_overview_storage();
    let store = ShaperSessionStore::new();
    let sid = begin_create(
        &store,
        &storage,
        "新建跨岛今日总览，汇总各岛今日状态，提供一键跳转入口",
    );

    let traced = store
        .step_shape_with_trace(
            &storage,
            &sid,
            &overview_ir(true, true).to_string(),
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("step compliant candidate");
    let preview_arena = match traced.step {
        ShapeStep::ReadyForPreview { preview_arena, .. } => preview_arena,
        other => panic!(
            "expected ReadyForPreview, got {other:?}; diagnostics={:?}",
            traced.trace.diagnostics
        ),
    };
    assert!(traced.trace.diagnostics.is_empty());

    // The resolved arena must surface the REAL source-island today record, not an empty state.
    let row_subtitle = preview_arena
        .nodes
        .iter()
        .find_map(|node| match &node.kind {
            FlatNodeKind::RecordRow {
                title, subtitle, ..
            } if title == SOURCE_TITLE => subtitle.clone(),
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected resolved RecordRow titled {SOURCE_TITLE}"));
    assert!(
        row_subtitle.contains(SOURCE_CATEGORY),
        "subtitle should carry real category: {row_subtitle}"
    );
    assert!(
        row_subtitle.contains("41"),
        "subtitle should carry real amount 41: {row_subtitle}"
    );

    // Refine rounds must keep both the catalog and the no-mirror guide.
    let refine = store
        .refine_shape(&sid, "再补充一个习惯脉搏的跳转入口", None)
        .expect("refine_shape");
    match refine {
        ShapeStep::NeedLlm { user_prompt, .. } => {
            assert!(user_prompt.contains(OTHER_ISLANDS_CATALOG_HEADER));
            assert!(user_prompt.contains("habit_pulse"));
            assert!(user_prompt.contains(CROSS_ISLAND_OVERVIEW_GUIDE));
        }
        other => panic!("expected NeedLlm on refine, got {other:?}"),
    }
}

#[test]
fn ordinary_create_is_not_guarded_even_with_multi_island_catalog() {
    let storage = open_overview_storage();
    let store = ShaperSessionStore::new();
    let sid = begin_create(
        &store,
        &storage,
        "做一个简洁的读书笔记小岛，用来记录书名和摘抄",
    );

    let traced = store
        .step_shape_with_trace(
            &storage,
            &sid,
            &plain_notes_ir().to_string(),
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("step ordinary notes candidate");
    assert!(
        matches!(traced.step, ShapeStep::ReadyForPreview { .. }),
        "ordinary create must pass untouched, got diagnostics {:?}",
        traced.trace.diagnostics
    );
    assert!(!traced
        .trace
        .diagnostics
        .iter()
        .any(|d| d.code.starts_with("cross_island_overview_")),);
}

#[test]
fn overview_with_empty_catalog_is_not_guarded_and_guide_is_absent() {
    let storage = HolmStorage::open_in_memory().expect("empty storage");
    let store = ShaperSessionStore::new();

    let step = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::CreateIsland,
                instruction: "新建跨岛今日总览".to_string(),
            },
        )
        .expect("begin");
    let sid = match step {
        ShapeStep::NeedLlm {
            session_id,
            user_prompt,
            ..
        } => {
            assert!(!user_prompt.contains(CROSS_ISLAND_OVERVIEW_GUIDE));
            assert!(!user_prompt.contains(OTHER_ISLANDS_CATALOG_HEADER));
            session_id
        }
        other => panic!("NeedLlm expected, got {other:?}"),
    };

    // No catalog => guard inactive: a local mirror-style candidate is not N6-rejected.
    let traced = store
        .step_shape_with_trace(
            &storage,
            &sid,
            &overview_ir(false, false).to_string(),
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("step with empty catalog");
    assert!(
        matches!(traced.step, ShapeStep::ReadyForPreview { .. }),
        "empty catalog must disable the N6 guard, got {:?}",
        traced.trace.diagnostics
    );
}

#[test]
fn overview_and_navigation_classifiers_match_the_fixed_design_tokens() {
    assert!(wants_cross_island_overview(
        "新建跨岛今日总览，汇总各岛状态"
    ));
    assert!(wants_cross_island_overview("跨岛汇总面板"));
    assert!(wants_cross_island_overview(
        "Create a cross-island Overview"
    ));
    assert!(wants_cross_island_overview("weekly summary"));
    assert!(!wants_cross_island_overview("做一个读书笔记小岛"));
    assert!(!wants_cross_island_overview("把金额数字改成红色"));

    assert!(wants_cross_island_navigation("加一个一键跳转入口"));
    assert!(wants_cross_island_navigation("放一个快捷 button"));
    assert!(wants_cross_island_navigation("a jump link"));
    // Token classifier is substring-based per the fixed design; the negative case must not
    // contain any exact trigger token.
    assert!(!wants_cross_island_navigation("只做只读展示与数据汇总"));
}
