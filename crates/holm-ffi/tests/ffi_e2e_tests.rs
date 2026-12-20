use std::collections::HashMap;
use std::path::PathBuf;

use holm_ffi::{
    FfiActionRequest, FfiDesktopColumn, FfiFlatNodeKind, FfiHolmValue, FfiShapeMode,
    FfiShapeRequest, FfiShapeStep, HolmEngine, HolmFfiError,
};
use serde_json::Value;

const NOW_MS: i64 = 1_800_000_000_000;
const TZ_OFFSET_SECS: i32 = 8 * 3600;

fn load_seed(name: &str) -> String {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = manifest_dir
        .join("../../seeds")
        .join(format!("{name}.json"));
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
}

#[test]
fn ffi_engine_end_to_end_seeds_actions_shaper_rollback_and_export() {
    let engine = HolmEngine::open_in_memory().expect("open in-memory engine");

    // 1. Install all 3 seeds idempotently.
    for seed_name in ["caffeine_tracker", "daily_ledger", "habit_pulse"] {
        let json = load_seed(seed_name);
        let id1 = engine
            .install_seed_if_empty(json.clone())
            .expect("install seed 1");
        let id2 = engine
            .install_seed_if_empty(json)
            .expect("install seed idempotent");
        assert_eq!(id1, seed_name);
        assert_eq!(id2, seed_name);
    }

    let islands = engine.list_islands().expect("list islands");
    assert_eq!(islands.len(), 3);

    // 2. Load caffeine_tracker home snapshot & verify flat arena structure.
    let snap = engine
        .load_island_snapshot(
            "caffeine_tracker".to_string(),
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            1,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("load snapshot");
    assert_eq!(snap.arena.snapshot_seq, 1);
    assert!(matches!(
        snap.arena.nodes[snap.arena.root_index as usize].kind,
        FfiFlatNodeKind::Page { .. }
    ));
    assert_eq!(
        snap.resolved_state.get("daily_limit_mg"),
        Some(&FfiHolmValue::Int { value: 400 })
    );

    // 3. Check confirm spec on delete_entry and execute form validation + insert.
    let confirm = engine
        .get_action_confirm("caffeine_tracker".to_string(), "delete_entry".to_string())
        .expect("get_action_confirm")
        .expect("delete_entry should have confirm");
    assert!(confirm.destructive);

    let invalid_create = engine
        .execute_action(FfiActionRequest {
            island_id: "caffeine_tracker".to_string(),
            action_id: "create_entry".to_string(),
            active_view_id: "home".to_string(),
            args: HashMap::new(),
            form_draft: HashMap::from([
                (
                    "drink".to_string(),
                    FfiHolmValue::Text {
                        value: "".to_string(),
                    },
                ),
                ("mg".to_string(), FfiHolmValue::Int { value: 120 }),
            ]),
            view_state: HashMap::new(),
            route_params: HashMap::new(),
            snapshot_seq: 2,
            now_ms: NOW_MS,
            tz_offset_secs: TZ_OFFSET_SECS,
        })
        .expect("execute_action validation error");
    assert!(!invalid_create.succeeded);
    assert!(invalid_create
        .field_errors
        .contains_key("create_input_drink"));
    assert!(!invalid_create.mutated);

    let valid_create = engine
        .execute_action(FfiActionRequest {
            island_id: "caffeine_tracker".to_string(),
            action_id: "create_entry".to_string(),
            active_view_id: "home".to_string(),
            args: HashMap::new(),
            form_draft: HashMap::from([
                (
                    "drink".to_string(),
                    FfiHolmValue::Text {
                        value: "手冲耶加雪菲".to_string(),
                    },
                ),
                ("mg".to_string(), FfiHolmValue::Float { value: 110.0 }),
                (
                    "taken_at".to_string(),
                    FfiHolmValue::TimestampMs { value: NOW_MS },
                ),
            ]),
            view_state: HashMap::new(),
            route_params: HashMap::new(),
            snapshot_seq: 3,
            now_ms: NOW_MS,
            tz_offset_secs: TZ_OFFSET_SECS,
        })
        .expect("execute_action valid create");
    assert!(valid_create.succeeded);
    assert!(valid_create.mutated);
    let updated_arena = valid_create.resolved_arena.expect("updated arena");
    assert_eq!(updated_arena.snapshot_seq, 3);
    assert!(updated_arena.nodes.iter().any(|n| matches!(
        &n.kind,
        FfiFlatNodeKind::RecordRow { title, .. } if title == "手冲耶加雪菲"
    )));

    // 4. Shaper Step Loop via FFI: self-heal + ReadyForPreview + commit_shape.
    let step1 = engine
        .begin_shape(FfiShapeRequest {
            mode: FfiShapeMode::PatchIsland {
                island_id: "caffeine_tracker".to_string(),
                selected_ir_node_id: Some("card_active_mg".to_string()),
            },
            instruction: "将当前体内残留卡片色调改为 warning 并新增必填 field".to_string(),
            inject_memories: true,
        })
        .expect("begin_shape");
    let session_id = match step1 {
        FfiShapeStep::NeedLlm {
            session_id,
            attempt: 1,
            system_prompt,
            user_prompt,
            ..
        } => {
            assert!(!system_prompt.is_empty());
            assert!(!user_prompt.contains("手冲耶加雪菲"));
            session_id
        }
        other => panic!("expected NeedLlm attempt 1, got {other:?}"),
    };

    // Attempt 1 intentionally tries forbidden `children` field in ui.update_node.
    let step2 = engine
        .step_shape(
            session_id.clone(),
            r#"{"kind":"patch","summary":"bad","ops":[{"op":"ui.update_node","view_id":"home","node_id":"card_active_mg","props_patch":{"children":[]}}]}"#.to_string(),
            NOW_MS + 1000,
            TZ_OFFSET_SECS,
        )
        .expect("step_shape attempt 1");
    assert!(matches!(
        step2,
        FfiShapeStep::NeedLlm {
            attempt: 2,
            ref stage_label,
            ..
        } if stage_label == "正在自动修复校验问题 (1/5)"
    ));

    // Attempt 2 heals cleanly and also adds a required field with default so schema_rev bumps.
    let step3 = engine
        .step_shape(
            session_id.clone(),
            r#"{"kind":"patch","summary":"更新卡片色调并新增温度字段","ops":[{"op":"schema.add_field","entity":"entry","field":"iced","spec":{"field_type":"bool","required":true,"default":false}},{"op":"ui.update_node","view_id":"home","node_id":"card_active_mg","props_patch":{"tone":"warning"}}]}"#.to_string(),
            NOW_MS + 2000,
            TZ_OFFSET_SECS,
        )
        .expect("step_shape attempt 2");
    match step3 {
        FfiShapeStep::ReadyForPreview {
            summary,
            change_items,
            preview_arena,
            ..
        } => {
            assert_eq!(summary, "更新卡片色调并新增温度字段");
            assert!(!change_items.is_empty());
            assert!(preview_arena
                .nodes
                .iter()
                .any(|n| n.ir_node_id == "card_active_mg" && n.diff_status.is_some()));
        }
        other => panic!("expected ReadyForPreview, got {other:?}"),
    }

    let rev2 = engine
        .commit_shape(session_id, NOW_MS + 3000)
        .expect("commit_shape");
    assert_eq!(rev2.schema_rev, 2);

    // 5. Discard session test (zero side effects).
    let discard_step = engine
        .begin_shape(FfiShapeRequest {
            mode: FfiShapeMode::CreateIsland,
            instruction: "测试丢弃会话".to_string(),
            inject_memories: true,
        })
        .expect("begin discard shape");
    if let FfiShapeStep::NeedLlm { session_id, .. } = discard_step {
        engine.discard_shape(session_id.clone());
        let err = engine
            .step_shape(session_id, "{}".to_string(), NOW_MS, TZ_OFFSET_SECS)
            .unwrap_err();
        assert!(matches!(err, HolmFfiError::NotFound { .. }));
    }

    // 6. List revisions and Time Machine rollback (passes Gate 2 + Gate 3).
    let revs = engine
        .list_revisions("caffeine_tracker".to_string())
        .expect("list_revisions");
    assert_eq!(revs.len(), 2);
    let initial_rev = revs.last().expect("initial revision");
    assert_eq!(initial_rev.schema_rev, 1);

    let rolled_back = engine
        .rollback_to_revision(
            "caffeine_tracker".to_string(),
            initial_rev.rev_id.clone(),
            NOW_MS + 4000,
            TZ_OFFSET_SECS,
        )
        .expect("rollback_to_revision");
    assert_eq!(rolled_back.schema_rev, 3);

    // 7. Verify list_islands() reflects live active record_count per island.
    let updated_islands = engine.list_islands().expect("list islands after insert");
    let caffeine_summary = updated_islands
        .iter()
        .find(|i| i.island_id == "caffeine_tracker")
        .expect("caffeine_tracker summary");
    assert_eq!(caffeine_summary.record_count, 1);
    let ledger_summary = updated_islands
        .iter()
        .find(|i| i.island_id == "daily_ledger")
        .expect("daily_ledger summary");
    assert_eq!(ledger_summary.record_count, 0);

    // 8. Export JSON escape hatch preserves all revisions and the inserted record.
    let exported_json = engine
        .export_island_json("caffeine_tracker".to_string())
        .expect("export_island_json");
    let exported: Value = serde_json::from_str(&exported_json).expect("parse export JSON");
    assert_eq!(exported["revisions"].as_array().unwrap().len(), 3);
    assert_eq!(exported["records"].as_array().unwrap().len(), 1);
    assert_eq!(exported["records"][0]["payload"]["drink"], "手冲耶加雪菲");
}

#[test]
fn ffi_engine_file_db_and_rollback_gate_rejection() {
    let tmp_dir = std::env::temp_dir().join(format!("holm_ffi_test_{}", std::process::id()));
    std::fs::create_dir_all(&tmp_dir).expect("create tmp dir");
    let db_path = tmp_dir.join("holm.sqlite");

    {
        let engine = HolmEngine::open(db_path.to_string_lossy().to_string()).expect("open file db");
        let ledger_json = load_seed("daily_ledger");
        engine
            .install_seed_if_empty(ledger_json)
            .expect("install daily_ledger");

        // Commit a revision that adds a new enum option "奖金" to category.
        let step = engine
            .begin_shape(FfiShapeRequest {
                mode: FfiShapeMode::PatchIsland {
                    island_id: "daily_ledger".to_string(),
                    selected_ir_node_id: None,
                },
                instruction: "在支出分类中新增「奖金」选项".to_string(),
                inject_memories: true,
            })
            .expect("begin_shape");
        let sid = match step {
            FfiShapeStep::NeedLlm { session_id, .. } => session_id,
            _ => panic!("expected NeedLlm"),
        };

        let mut ledger_ir: holm_ir::IslandIr =
            serde_json::from_str(&load_seed("daily_ledger")).unwrap();
        ledger_ir
            .schema
            .entities
            .get_mut("transaction")
            .unwrap()
            .fields
            .get_mut("category")
            .unwrap()
            .enum_values
            .as_mut()
            .unwrap()
            .push("奖金".to_string());
        let create_like_patch = serde_json::json!({
            "kind": "patch",
            "summary": "扩展分类选项为含奖金",
            "ops": [{
                "op": "schema.deprecate_field",
                "entity": "transaction",
                "field": "note",
                "deprecated_at": NOW_MS
            }]
        });
        // Apply a valid patch first, then test invalid rollback target lookup.
        let step2 = engine
            .step_shape(
                sid.clone(),
                create_like_patch.to_string(),
                NOW_MS,
                TZ_OFFSET_SECS,
            )
            .expect("step_shape");
        assert!(matches!(step2, FfiShapeStep::ReadyForPreview { .. }));
        engine.commit_shape(sid, NOW_MS + 100).expect("commit");
    }

    // Reopen file DB, insert a record using the expanded v2 enum value `"奖金"`,
    // and verify Gate 3 rejects rollback to v1 (`ValidationFailed`) without leaking record values.
    {
        let mut ledger_v2: holm_ir::IslandIr =
            serde_json::from_str(&load_seed("daily_ledger")).unwrap();
        ledger_v2
            .schema
            .entities
            .get_mut("transaction")
            .unwrap()
            .fields
            .get_mut("category")
            .unwrap()
            .enum_values
            .as_mut()
            .unwrap()
            .push("奖金".to_string());
        let storage = holm_storage::HolmStorage::open(&db_path).expect("open storage");
        storage
            .commit_revision(
                "daily_ledger",
                None,
                &serde_json::to_string(&ledger_v2).unwrap(),
                None,
                "扩展分类枚举支持奖金",
                true,
                NOW_MS + 200,
            )
            .expect("commit v2 with 奖金 enum");
    }

    let reopened = HolmEngine::open(db_path.to_string_lossy().to_string()).expect("reopen");
    assert_eq!(reopened.list_islands().unwrap().len(), 1);
    let revs = reopened.list_revisions("daily_ledger".to_string()).unwrap();
    assert_eq!(revs.len(), 3);
    let v1_rev_id = revs
        .iter()
        .find(|r| r.schema_rev == 1)
        .expect("v1 revision")
        .rev_id
        .clone();

    let secret_tx_title = "SECRET_YEAR_END_BONUS_9981";
    let tx_outcome = reopened
        .execute_action(FfiActionRequest {
            island_id: "daily_ledger".to_string(),
            action_id: "create_tx".to_string(),
            active_view_id: "home".to_string(),
            args: HashMap::new(),
            form_draft: HashMap::from([
                (
                    "title".to_string(),
                    FfiHolmValue::Text {
                        value: secret_tx_title.to_string(),
                    },
                ),
                ("amount".to_string(), FfiHolmValue::Float { value: 8888.0 }),
                (
                    "kind".to_string(),
                    FfiHolmValue::Text {
                        value: "income".to_string(),
                    },
                ),
                (
                    "category".to_string(),
                    FfiHolmValue::Text {
                        value: "奖金".to_string(),
                    },
                ),
                (
                    "spent_at".to_string(),
                    FfiHolmValue::TimestampMs { value: NOW_MS },
                ),
            ]),
            view_state: HashMap::new(),
            route_params: HashMap::new(),
            snapshot_seq: 1,
            now_ms: NOW_MS,
            tz_offset_secs: TZ_OFFSET_SECS,
        })
        .expect("insert v2 record with 奖金 category");
    assert!(tx_outcome.succeeded);
    assert_eq!(reopened.list_islands().unwrap()[0].record_count, 1);

    let gate3_err = reopened
        .rollback_to_revision(
            "daily_ledger".to_string(),
            v1_rev_id,
            NOW_MS + 300,
            TZ_OFFSET_SECS,
        )
        .unwrap_err();
    match gate3_err {
        HolmFfiError::ValidationFailed { message } => {
            assert!(
                message.contains("Gate 3") && message.contains("record_enum_value_conflict"),
                "unexpected Gate 3 error message: {message}"
            );
            assert!(
                !message.contains(secret_tx_title),
                "Gate 3 diagnostic must redact private record values"
            );
        }
        other => panic!("expected ValidationFailed from Gate 3 rollback check, got {other:?}"),
    }

    let missing_rb = reopened
        .rollback_to_revision(
            "daily_ledger".to_string(),
            "non_existent_rev".to_string(),
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .unwrap_err();
    assert!(matches!(missing_rb, HolmFfiError::NotFound { .. }));

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn ffi_menubar_snapshot_refine_cancel_and_desktop_column_e2e() {
    let engine = HolmEngine::open_in_memory().expect("open in-memory engine");
    for seed_name in ["caffeine_tracker", "daily_ledger", "habit_pulse"] {
        engine
            .install_seed_if_empty(load_seed(seed_name))
            .expect("install seed");
    }

    // 1. Menu Bar snapshot reflects view_state (habit_pulse) and falls back cleanly (daily_ledger).
    let habit_toggle = engine
        .execute_action(FfiActionRequest {
            island_id: "habit_pulse".to_string(),
            action_id: "toggle_today_checkin".to_string(),
            active_view_id: "home".to_string(),
            args: HashMap::new(),
            form_draft: HashMap::new(),
            view_state: HashMap::from([(
                "selected_habit".to_string(),
                FfiHolmValue::Text {
                    value: "拉伸冥想".to_string(),
                },
            )]),
            route_params: HashMap::new(),
            snapshot_seq: 10,
            now_ms: NOW_MS,
            tz_offset_secs: TZ_OFFSET_SECS,
        })
        .expect("toggle habit");
    assert!(habit_toggle.succeeded);

    let habit_mb = engine
        .load_menubar_snapshot(
            "habit_pulse".to_string(),
            HashMap::from([(
                "selected_habit".to_string(),
                FfiHolmValue::Text {
                    value: "拉伸冥想".to_string(),
                },
            )]),
            11,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("habit menubar snapshot");
    assert_eq!(habit_mb.pill_icon.as_deref(), Some("🔥"));
    assert_eq!(habit_mb.pill_text, "1天");
    assert_eq!(habit_mb.arena.snapshot_seq, 11);

    let ledger_mb = engine
        .load_menubar_snapshot(
            "daily_ledger".to_string(),
            HashMap::new(),
            12,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("ledger menubar snapshot");
    assert_eq!(ledger_mb.pill_icon, None);
    assert!(ledger_mb.pill_text.starts_with('¥'));

    // 2. FFI refine_shape + cancel_refine + SessionBusy + desktop_column patch + single-revision commit.
    let step0 = engine
        .begin_shape(FfiShapeRequest {
            mode: FfiShapeMode::PatchIsland {
                island_id: "caffeine_tracker".to_string(),
                selected_ir_node_id: Some("sec_quick_add".to_string()),
            },
            instruction: "把快捷打卡区设为通栏".to_string(),
            inject_memories: true,
        })
        .expect("begin_shape");
    let sid = match step0 {
        FfiShapeStep::NeedLlm { session_id, .. } => session_id,
        other => panic!("expected NeedLlm, got {other:?}"),
    };

    // Calling refine_shape while round 0 is still in flight maps BridgeError::SessionBusy -> HolmFfiError::Bridge.
    let busy_err = engine
        .refine_shape(sid.clone(), "过早追问".to_string(), None)
        .unwrap_err();
    assert!(matches!(busy_err, HolmFfiError::Bridge { .. }));

    let p0 = engine
        .step_shape(
            sid.clone(),
            r#"{"kind":"patch","summary":"快捷打卡通栏","ops":[{"op":"ui.update_node","view_id":"home","node_id":"sec_quick_add","props_patch":{"column":"full"}}]}"#.to_string(),
            NOW_MS + 100,
            TZ_OFFSET_SECS,
        )
        .expect("step 0");
    match p0 {
        FfiShapeStep::ReadyForPreview { preview_arena, .. } => {
            let sec = preview_arena
                .nodes
                .iter()
                .find(|n| n.ir_node_id == "sec_quick_add")
                .unwrap();
            assert_eq!(sec.desktop_column, Some(FfiDesktopColumn::Full));
        }
        other => panic!("expected ReadyForPreview, got {other:?}"),
    }

    // Start round 1 then cancel_refine -> round 0 preview remains committable!
    let r1 = engine
        .refine_shape(
            sid.clone(),
            "改为右栏".to_string(),
            Some("sec_quick_add".to_string()),
        )
        .expect("refine 1");
    assert!(matches!(r1, FfiShapeStep::NeedLlm { .. }));
    engine.cancel_refine(sid.clone());

    let rev = engine
        .commit_shape(sid, NOW_MS + 200)
        .expect("commit after cancel_refine");
    assert_eq!(rev.summary, "快捷打卡通栏");

    let snap_after = engine
        .load_island_snapshot(
            "caffeine_tracker".to_string(),
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            20,
            NOW_MS + 300,
            TZ_OFFSET_SECS,
        )
        .expect("load snapshot after commit");
    let sec_after = snap_after
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "sec_quick_add")
        .unwrap();
    assert_eq!(sec_after.desktop_column, Some(FfiDesktopColumn::Full));
}
