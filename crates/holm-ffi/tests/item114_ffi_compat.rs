//! Item114 FFI boundary regression: the legacy AI `travel_wishlist` IR must be
//! projected at every holm-ffi parse site (snapshot + action + confirm), so the
//! shipped UniFFI surface (Swift/Kotlin) receives Chinese schema labels,
//! localized bool status and executable row actions.

use std::collections::HashMap;
use std::path::PathBuf;

use holm_ffi::{
    FfiActionRequest, FfiFlatNodeKind, FfiHolmValue, FfiNavigationInstruction, HolmEngine,
    HolmFfiError,
};
use holm_storage::HolmStorage;

const NOW_MS: i64 = 1_797_480_000_000;
const TZ_OFFSET_SECS: i32 = 8 * 3600;

fn travel_ir() -> String {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = manifest_dir.join("../holm-runtime/tests/fixtures/item114_travel_wishlist.json");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read travel fixture {}: {e}", path.display()))
}

fn b09_ir() -> String {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = manifest_dir.join("../holm-runtime/tests/fixtures/item119_b09_applied_ir.json");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read B09 fixture {}: {e}", path.display()))
}

fn r4_travel_ir() -> String {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = manifest_dir.join("../holm-runtime/tests/fixtures/r4_qa5_travel_wishlist.json");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read R4 travel fixture {}: {e}", path.display()))
}

fn r5_e3_travel_ir() -> String {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path =
        manifest_dir.join("../holm-runtime/tests/fixtures/r5_e3_travel_wishlist_on_tap.json");
    std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "failed to read R5 E3 travel fixture {}: {e}",
            path.display()
        )
    })
}

fn action_request(
    action_id: &str,
    active_view_id: &str,
    args: HashMap<String, FfiHolmValue>,
    form_draft: HashMap<String, FfiHolmValue>,
    route_params: HashMap<String, FfiHolmValue>,
    seq: u64,
) -> FfiActionRequest {
    FfiActionRequest {
        island_id: "travel_wishlist".to_string(),
        action_id: action_id.to_string(),
        active_view_id: active_view_id.to_string(),
        args,
        form_draft,
        view_state: HashMap::new(),
        route_params,
        snapshot_seq: seq,
        now_ms: NOW_MS,
        tz_offset_secs: TZ_OFFSET_SECS,
    }
}

#[test]
fn ffi_projects_legacy_travel_ir_through_snapshot_action_and_confirm() {
    let engine = HolmEngine::open_in_memory().expect("open in-memory engine");
    let island_id = engine
        .install_seed_if_empty(travel_ir())
        .expect("legacy travel IR must install (projection is parse-time only)");
    assert_eq!(island_id, "travel_wishlist");

    // --- Create form: schema Chinese labels + localized placeholders --------
    let add = engine
        .load_island_snapshot(
            island_id.clone(),
            "add".to_string(),
            HashMap::new(),
            HashMap::new(),
            1,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("load add snapshot");

    let input_name = add
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "input_name")
        .expect("input_name node");
    match &input_name.kind {
        FfiFlatNodeKind::FieldInput {
            label, placeholder, ..
        } => {
            assert_eq!(label, "名称");
            assert_eq!(placeholder.as_deref(), Some("请输入名称"));
        }
        other => panic!("input_name should be FieldInput, got {other:?}"),
    }

    let input_desire = add
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "input_desire")
        .expect("input_desire node");
    match &input_desire.kind {
        FfiFlatNodeKind::FieldInput {
            label,
            placeholder,
            min,
            max,
            ..
        } => {
            assert_eq!(label, "想去程度（1–5）");
            assert_eq!(placeholder.as_deref(), Some("1–5"));
            assert_eq!(*min, Some(1.0));
            assert_eq!(*max, Some(5.0));
        }
        other => panic!("input_desire should be FieldInput, got {other:?}"),
    }

    // --- Insert one row through the FFI action boundary --------------------
    let draft = HashMap::from([
        (
            "name".to_string(),
            FfiHolmValue::Text {
                value: "京都岚山".to_string(),
            },
        ),
        (
            "location".to_string(),
            FfiHolmValue::Text {
                value: "日本京都".to_string(),
            },
        ),
        ("desire".to_string(), FfiHolmValue::Int { value: 5 }),
    ]);
    let inserted = engine
        .execute_action(action_request(
            "add_destination",
            "add",
            HashMap::new(),
            draft,
            HashMap::new(),
            2,
        ))
        .expect("add_destination");
    assert!(inserted.succeeded);
    assert!(
        inserted
            .toasts
            .iter()
            .any(|t| format!("{t:?}").contains("已添加旅行愿望")),
        "create feedback toast expected: {:?}",
        inserted.toasts
    );
    assert!(
        inserted
            .navigation
            .iter()
            .any(|n| matches!(n, FfiNavigationInstruction::Dismiss)),
        "create must dismiss the form after save: {:?}",
        inserted.navigation
    );

    // --- Home row: no literal bool, Chinese status + scale -----------------
    let home = engine
        .load_island_snapshot(
            island_id.clone(),
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            3,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("load home snapshot");

    let row = home
        .arena
        .nodes
        .iter()
        .find_map(|n| match &n.kind {
            FfiFlatNodeKind::RecordRow {
                title,
                subtitle,
                on_tap,
                ..
            } => Some((
                n.ir_node_id.clone(),
                title.clone(),
                subtitle.clone(),
                on_tap.clone(),
            )),
            _ => None,
        })
        .expect("record row");
    let (row_id, title, subtitle, on_tap) = row;
    assert_eq!(row_id, "list_row");
    assert_eq!(title, "京都岚山");
    let subtitle = subtitle.expect("subtitle");
    assert_eq!(subtitle, "日本京都 · 想去程度 5/5 · 未打卡");
    assert!(!subtitle.contains("false"));

    let on_tap = on_tap.expect("row on_tap binding");
    assert_eq!(on_tap.action, "it114_open_edit_destination");
    let record_id = match on_tap.params.get("record_id") {
        Some(FfiHolmValue::Text { value }) => value.clone(),
        other => panic!("record_id param should be text, got {other:?}"),
    };
    assert!(record_id.starts_with("01"), "real row id: {record_id}");

    // --- Legacy check_in action survives as an icon button with real id -----
    let checkin = home
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "it114_btn_destination_check_in_0")
        .expect("check-in icon button");
    let checkin_binding = match &checkin.kind {
        FfiFlatNodeKind::IconButton { label, action, .. } => {
            assert_eq!(label, "打卡");
            action.clone()
        }
        other => panic!("check-in node should be IconButton, got {other:?}"),
    };
    assert_eq!(checkin_binding.action, "check_in");
    assert_eq!(
        checkin_binding.params.get("id"),
        Some(&FfiHolmValue::Text {
            value: record_id.clone()
        })
    );

    // --- Synthesized delete carries the Item113 confirmation spec -----------
    let delete_confirm = engine
        .get_action_confirm(island_id.clone(), "it114_delete_destination".to_string())
        .expect("confirm lookup")
        .expect("delete confirm");
    assert!(delete_confirm.destructive);

    let delete_btn = home
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "it114_delete_btn_destination")
        .expect("delete icon button");
    let delete_binding = match &delete_btn.kind {
        FfiFlatNodeKind::IconButton { action, .. } => action.clone(),
        other => panic!("delete node should be IconButton, got {other:?}"),
    };
    assert_eq!(delete_binding.action, "it114_delete_destination");
    assert_eq!(
        delete_binding.params.get("record_id"),
        Some(&FfiHolmValue::Text {
            value: record_id.clone()
        })
    );

    // --- Executing check-in flips the localized status ---------------------
    let mut args = HashMap::new();
    args.insert("id".to_string(), FfiHolmValue::Text { value: record_id });
    let checked = engine
        .execute_action(action_request(
            "check_in",
            "home",
            args,
            HashMap::new(),
            HashMap::new(),
            4,
        ))
        .expect("check_in");
    assert!(checked.succeeded);
    assert!(
        checked
            .toasts
            .iter()
            .any(|t| format!("{t:?}").contains("已打卡")),
        "check-in feedback: {:?}",
        checked.toasts
    );

    let home2 = engine
        .load_island_snapshot(
            island_id,
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            5,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("reload home");
    let subtitle2 = home2
        .arena
        .nodes
        .iter()
        .find_map(|n| match &n.kind {
            FfiFlatNodeKind::RecordRow { subtitle, .. } => subtitle.clone(),
            _ => None,
        })
        .expect("row subtitle");
    assert_eq!(subtitle2, "日本京都 · 想去程度 5/5 · 已打卡");
}

#[test]
fn ffi_projects_b09_bare_ai_ir_into_interactive_card() {
    let engine = HolmEngine::open_in_memory().expect("open in-memory engine");
    let island_id = engine
        .install_seed_if_empty(b09_ir())
        .expect("B09 IR must install raw; projection is parse-time only");
    assert_eq!(island_id, "travel_wishlist");

    // Bare field labels are dictionary-projected to Chinese with placeholders.
    let add = engine
        .load_island_snapshot(
            island_id.clone(),
            "add_form".to_string(),
            HashMap::new(),
            HashMap::new(),
            1,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("load add_form snapshot");
    let input_desire = add
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "input_desire")
        .expect("input_desire");
    match &input_desire.kind {
        FfiFlatNodeKind::FieldInput {
            label, placeholder, ..
        } => {
            assert_eq!(label, "想去程度");
            assert_eq!(placeholder.as_deref(), Some("1–5"));
        }
        other => panic!("expected FieldInput, got {other:?}"),
    }
    let input_title = add
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "input_title")
        .expect("input_title");
    match &input_title.kind {
        FfiFlatNodeKind::FieldInput {
            label, placeholder, ..
        } => {
            assert_eq!(label, "名称");
            assert_eq!(placeholder.as_deref(), Some("请输入名称"));
        }
        other => panic!("expected FieldInput, got {other:?}"),
    }

    // Insert a wish.
    let draft = HashMap::from([
        (
            "title".to_string(),
            FfiHolmValue::Text {
                value: "冲绳海边".to_string(),
            },
        ),
        (
            "place".to_string(),
            FfiHolmValue::Text {
                value: "日本冲绳".to_string(),
            },
        ),
        ("desire".to_string(), FfiHolmValue::Int { value: 4 }),
    ]);
    let inserted = engine
        .execute_action(action_request(
            "add_wish",
            "add_form",
            HashMap::new(),
            draft,
            HashMap::new(),
            2,
        ))
        .expect("add_wish");
    assert!(inserted.succeeded);
    assert!(
        inserted
            .navigation
            .iter()
            .any(|n| matches!(n, FfiNavigationInstruction::Dismiss)),
        "create should dismiss: {:?}",
        inserted.navigation
    );

    // Home card: supplemented degree + check-in status rendered Chinese.
    let home = engine
        .load_island_snapshot(
            island_id.clone(),
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            3,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("home snapshot");
    let row = home
        .arena
        .nodes
        .iter()
        .find_map(|n| match &n.kind {
            FfiFlatNodeKind::RecordRow {
                subtitle, on_tap, ..
            } => Some((n.ir_node_id.clone(), subtitle.clone(), on_tap.clone())),
            _ => None,
        })
        .expect("record row");
    assert_eq!(row.0, "wish_list_row");
    let subtitle = row.1.expect("subtitle");
    assert_eq!(subtitle, "日本冲绳 · 想去程度 4/5 · 未打卡");
    assert!(!subtitle.contains("true"));
    assert!(!subtitle.contains("false"));
    let on_tap = row.2.expect("on_tap");
    assert_eq!(on_tap.action, "it114_open_edit_wish");
    let record_id = match on_tap.params.get("record_id") {
        Some(FfiHolmValue::Text { value }) => value.clone(),
        other => panic!("record_id: {other:?}"),
    };
    assert!(record_id.starts_with("01"));

    // Check-in button binds the AI's own check_in action via args.id.
    let checkin = home
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "it114_checkin_btn_wish")
        .expect("checkin button");
    let checkin_binding = match &checkin.kind {
        FfiFlatNodeKind::IconButton { label, action, .. } => {
            assert_eq!(label, "打卡");
            action.clone()
        }
        other => panic!("checkin: {other:?}"),
    };
    assert_eq!(checkin_binding.action, "check_in");
    assert_eq!(
        checkin_binding.params.get("id"),
        Some(&FfiHolmValue::Text {
            value: record_id.clone()
        })
    );

    // Edit button + delete button exist in the action row.
    let edit_btn = home
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "it114_edit_btn_wish")
        .expect("edit button");
    match &edit_btn.kind {
        FfiFlatNodeKind::IconButton { action, .. } => {
            assert_eq!(action.action, "it114_open_edit_wish")
        }
        other => panic!("edit: {other:?}"),
    }
    let delete_confirm = engine
        .get_action_confirm(island_id.clone(), "it114_delete_wish".to_string())
        .expect("confirm lookup")
        .expect("delete confirm");
    assert!(delete_confirm.destructive);

    // Check-in through FFI persists and re-renders 已打卡.
    let mut args = HashMap::new();
    args.insert(
        "id".to_string(),
        FfiHolmValue::Text {
            value: record_id.clone(),
        },
    );
    let checked = engine
        .execute_action(action_request(
            "check_in",
            "home",
            args,
            HashMap::new(),
            HashMap::new(),
            4,
        ))
        .expect("check_in");
    assert!(checked.succeeded);
    assert!(
        checked
            .toasts
            .iter()
            .any(|t| format!("{t:?}").contains("已打卡")),
        "{:?}",
        checked.toasts
    );
    let home2 = engine
        .load_island_snapshot(
            island_id.clone(),
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            5,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("home2");
    let subtitle2 = home2
        .arena
        .nodes
        .iter()
        .find_map(|n| match &n.kind {
            FfiFlatNodeKind::RecordRow { subtitle, .. } => subtitle.clone(),
            _ => None,
        })
        .expect("subtitle2");
    assert_eq!(subtitle2, "日本冲绳 · 想去程度 4/5 · 已打卡");

    // Delete through FFI is a real soft delete.
    let mut del_args = HashMap::new();
    del_args.insert(
        "record_id".to_string(),
        FfiHolmValue::Text { value: record_id },
    );
    let deleted = engine
        .execute_action(action_request(
            "it114_delete_wish",
            "home",
            del_args,
            HashMap::new(),
            HashMap::new(),
            6,
        ))
        .expect("delete");
    assert!(deleted.succeeded);
    assert!(deleted.had_delete);

    // Empty state CTA is present in the projected IR loaded by the engine.
    let empty_snapshot = engine
        .load_island_snapshot(
            island_id,
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            7,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("home3");
    // With the row deleted the empty-state node renders with the create action.
    let empty = empty_snapshot
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "wish_list_empty")
        .expect("empty state node");
    match &empty.kind {
        FfiFlatNodeKind::EmptyState {
            action,
            action_label,
            ..
        } => {
            let binding = action.as_ref().expect("empty action binding");
            assert_eq!(binding.action, "it114_open_create_wish");
            assert_eq!(action_label.as_deref(), Some("添加旅行愿望"));
        }
        other => panic!("empty state: {other:?}"),
    }
}

#[test]
fn ffi_projects_r4_chinese_nested_travel_wishlist_checkin_edit_and_delete() {
    // 0a. Lock Slice A Gate 2: a fresh DB rejects the raw pre-Item129 R4 fixture because
    //     `views.edit_wish` omits `record_id` (`edit_form_missing_record_id`).
    let fresh = HolmEngine::open_in_memory().expect("open fresh in-memory engine");
    match fresh.install_seed_if_empty(r4_travel_ir()) {
        Err(HolmFfiError::ValidationFailed { message }) => {
            assert!(
                message.contains("edit_form_missing_record_id"),
                "expected Gate 2 edit_form_missing_record_id, got: {message}"
            );
        }
        other => {
            panic!("expected Gate 2 ValidationFailed(edit_form_missing_record_id), got: {other:?}")
        }
    }

    // 0b. Model an already-persisted pre-Item129 legacy SQLite row by seeding raw JSON
    //     directly via HolmStorage (bypassing install_seed_if_empty Gate 2), then opening
    //     HolmEngine on that same file DB so compat projection runs at FFI parse sites.
    struct TempDirGuard(PathBuf);
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let tmp_dir =
        std::env::temp_dir().join(format!("holm_ffi_item114_r4_legacy_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).expect("create temp db dir");
    let _guard = TempDirGuard(tmp_dir.clone());
    let db_path = tmp_dir.join("holm.sqlite");

    {
        let storage = HolmStorage::open(&db_path).expect("open HolmStorage for legacy seed");
        storage
            .install_deterministic_seed(
                "travel_wishlist",
                "旅行愿望清单",
                &r4_travel_ir(),
                "pre-Item129 legacy R4 travel_wishlist row",
                NOW_MS,
            )
            .expect("persist raw pre-Item129 legacy travel_wishlist row");
    }

    let engine = HolmEngine::open(db_path.to_string_lossy().to_string())
        .expect("open HolmEngine on legacy pre-Item129 db");
    let island_id = "travel_wishlist".to_string();

    // 1. Insert a wish through `add_wish` (leaving season="any", priority="medium", visited=false).
    let draft = HashMap::from([
        (
            "destination".to_string(),
            FfiHolmValue::Text {
                value: "京都".to_string(),
            },
        ),
        (
            "country".to_string(),
            FfiHolmValue::Text {
                value: "日本".to_string(),
            },
        ),
        ("budget".to_string(), FfiHolmValue::Int { value: 8000 }),
        (
            "note".to_string(),
            FfiHolmValue::Text {
                value: "清水寺与岚山".to_string(),
            },
        ),
    ]);
    let inserted = engine
        .execute_action(action_request(
            "add_wish",
            "create_wish",
            HashMap::new(),
            draft,
            HashMap::new(),
            1,
        ))
        .expect("add_wish");
    assert!(inserted.succeeded);
    assert!(
        inserted
            .toasts
            .iter()
            .any(|t| t.message.contains("已添加旅行心愿")),
        "create toast: {:?}",
        inserted.toasts
    );
    assert!(inserted
        .navigation
        .iter()
        .any(|n| matches!(n, FfiNavigationInstruction::Dismiss)));

    // 2. Load home snapshot: nested `wish_list_node` (`page -> section -> list`) renders
    //    `v_stack` card with `on_tap`, localized season/check-in subtitle, and 3 icon buttons.
    let home = engine
        .load_island_snapshot(
            island_id.clone(),
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            2,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("home snapshot");

    assert!(
        home.arena
            .nodes
            .iter()
            .any(|n| n.ir_node_id == "wish_list_node"),
        "nested wish_list_node must render"
    );

    let row_node = home
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "auto_record_row_15")
        .expect("projected record_row");
    let record_id = match &row_node.kind {
        FfiFlatNodeKind::RecordRow {
            title,
            subtitle,
            on_tap,
            ..
        } => {
            assert_eq!(title, "京都");
            assert_eq!(
                subtitle.as_deref(),
                Some("日本 · 不限 · 预算 8000 · 未打卡")
            );
            let tap = on_tap.as_ref().expect("on_tap binding");
            assert_eq!(tap.action, "it114_open_edit_wish");
            match tap.params.get("record_id") {
                Some(FfiHolmValue::Text { value }) => value.clone(),
                other => panic!("expected text record_id, got {other:?}"),
            }
        }
        other => panic!("expected RecordRow, got {other:?}"),
    };
    assert!(record_id.starts_with("01"));

    // Check-in, Edit, and Delete buttons are all present on the card.
    let checkin_btn = home
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "it114_checkin_btn_wish")
        .expect("check-in button");
    match &checkin_btn.kind {
        FfiFlatNodeKind::IconButton { label, action, .. } => {
            assert_eq!(label, "打卡");
            assert_eq!(action.action, "it114_checkin_wish");
            assert_eq!(
                action.params.get("record_id"),
                Some(&FfiHolmValue::Text {
                    value: record_id.clone()
                })
            );
        }
        other => panic!("expected IconButton, got {other:?}"),
    }

    let edit_btn = home
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "it114_edit_btn_wish")
        .expect("edit button");
    match &edit_btn.kind {
        FfiFlatNodeKind::IconButton { label, action, .. } => {
            assert_eq!(label, "编辑");
            assert_eq!(action.action, "it114_open_edit_wish");
        }
        other => panic!("expected IconButton, got {other:?}"),
    }

    let delete_confirm = engine
        .get_action_confirm(island_id.clone(), "it114_delete_wish".to_string())
        .expect("get_action_confirm")
        .expect("destructive delete confirm");
    assert!(delete_confirm.destructive);
    assert_eq!(delete_confirm.title, "确认删除旅行心愿？");

    // 3. Execute check-in through FFI -> `visited` becomes true and card renders `已打卡`.
    let checked = engine
        .execute_action(action_request(
            "it114_checkin_wish",
            "home",
            HashMap::from([(
                "record_id".to_string(),
                FfiHolmValue::Text {
                    value: record_id.clone(),
                },
            )]),
            HashMap::new(),
            HashMap::new(),
            3,
        ))
        .expect("execute check-in");
    assert!(checked.succeeded);
    assert!(checked.toasts.iter().any(|t| t.message == "已打卡"));

    // 4. Tap row (`it114_open_edit_wish`), load edit sheet snapshot, and save edit.
    let opened = engine
        .execute_action(action_request(
            "it114_open_edit_wish",
            "home",
            HashMap::from([(
                "record_id".to_string(),
                FfiHolmValue::Text {
                    value: record_id.clone(),
                },
            )]),
            HashMap::new(),
            HashMap::new(),
            4,
        ))
        .expect("open edit");
    assert!(opened.succeeded);

    let route_params = HashMap::from([(
        "record_id".to_string(),
        FfiHolmValue::Text {
            value: record_id.clone(),
        },
    )]);
    let edit_snap = engine
        .load_island_snapshot(
            island_id.clone(),
            "it114_edit_wish".to_string(),
            HashMap::new(),
            route_params.clone(),
            5,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("load synthesized edit sheet");
    let form_node = edit_snap
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "it114_edit_form_wish")
        .expect("it114_edit_form_wish");
    match &form_node.kind {
        FfiFlatNodeKind::Form {
            record_id: rid,
            initial_values,
            ..
        } => {
            assert_eq!(rid.as_deref(), Some(record_id.as_str()));
            assert_eq!(
                initial_values.get("destination"),
                Some(&FfiHolmValue::Text {
                    value: "京都".to_string()
                })
            );
            assert_eq!(
                initial_values.get("visited"),
                Some(&FfiHolmValue::Bool { value: true })
            );
        }
        other => panic!("expected Form, got {other:?}"),
    }

    let edit_draft = HashMap::from([
        (
            "destination".to_string(),
            FfiHolmValue::Text {
                value: "京都宇治".to_string(),
            },
        ),
        (
            "country".to_string(),
            FfiHolmValue::Text {
                value: "日本".to_string(),
            },
        ),
        ("budget".to_string(), FfiHolmValue::Int { value: 9200 }),
        (
            "season".to_string(),
            FfiHolmValue::Text {
                value: "spring".to_string(),
            },
        ),
        (
            "priority".to_string(),
            FfiHolmValue::Text {
                value: "high".to_string(),
            },
        ),
        ("visited".to_string(), FfiHolmValue::Bool { value: true }),
        (
            "note".to_string(),
            FfiHolmValue::Text {
                value: "樱花与抹茶".to_string(),
            },
        ),
    ]);
    let saved = engine
        .execute_action(action_request(
            "it114_save_edit_wish",
            "it114_edit_wish",
            HashMap::new(),
            edit_draft,
            route_params,
            6,
        ))
        .expect("save edit");
    assert!(saved.succeeded);
    assert!(saved.toasts.iter().any(|t| t.message == "已保存修改"));
    assert!(saved
        .navigation
        .iter()
        .any(|n| matches!(n, FfiNavigationInstruction::Dismiss)));

    let home_after_edit = engine
        .load_island_snapshot(
            island_id.clone(),
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            7,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("reload home after edit");
    let updated_row = home_after_edit
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "auto_record_row_15")
        .expect("updated row");
    match &updated_row.kind {
        FfiFlatNodeKind::RecordRow {
            title, subtitle, ..
        } => {
            assert_eq!(title, "京都宇治");
            assert_eq!(
                subtitle.as_deref(),
                Some("日本 · 春季 · 预算 9200 · 已打卡")
            );
        }
        other => panic!("expected RecordRow, got {other:?}"),
    }

    // 5. Execute delete through FFI -> soft-deleted and empty-state CTA renders.
    let deleted = engine
        .execute_action(action_request(
            "it114_delete_wish",
            "home",
            HashMap::from([(
                "record_id".to_string(),
                FfiHolmValue::Text { value: record_id },
            )]),
            HashMap::new(),
            HashMap::new(),
            8,
        ))
        .expect("delete wish");
    assert!(deleted.succeeded);
    assert!(deleted.had_delete);

    let home_empty = engine
        .load_island_snapshot(
            island_id,
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            9,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("empty home snapshot");
    let empty_node = home_empty
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "wish_list_node_empty")
        .expect("wish_list_node_empty");
    match &empty_node.kind {
        FfiFlatNodeKind::EmptyState {
            action,
            action_label,
            ..
        } => {
            assert_eq!(
                action.as_ref().map(|a| a.action.as_str()),
                Some("item109_nav_create_wish")
            );
            assert_eq!(action_label.as_deref(), Some("新增心愿"));
        }
        other => panic!("expected EmptyState, got {other:?}"),
    }
}

#[test]
fn ffi_keeps_cross_island_readonly_list_and_all_curated_seeds_free_of_compat_buttons() {
    let engine = HolmEngine::open_in_memory().expect("open in-memory engine");

    // 1. Install all 9 curated seeds and verify zero `it114_` nodes are injected.
    let seeds_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../seeds");
    let mut installed_seeds = 0usize;
    for entry in std::fs::read_dir(&seeds_dir).expect("read seeds dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let raw = std::fs::read_to_string(&path).expect("read seed");
        let seed_id = engine.install_seed_if_empty(raw).expect("install seed");
        let snap = engine
            .load_island_snapshot(
                seed_id.clone(),
                "home".to_string(),
                HashMap::new(),
                HashMap::new(),
                1,
                NOW_MS,
                TZ_OFFSET_SECS,
            )
            .expect("load seed home snapshot");
        assert!(
            !snap
                .arena
                .nodes
                .iter()
                .any(|n| n.ir_node_id.starts_with("it114_")),
            "curated seed `{seed_id}` must never contain synthesized it114 nodes"
        );
        installed_seeds += 1;
    }
    assert_eq!(installed_seeds, 13, "all 13 curated seeds must be verified");

    // 2. Seed one transaction in `daily_ledger`, then install a cross-island read-only
    //    overview island (`source_island_id: "daily_ledger"`) and confirm its list row
    //    stays strictly read-only (no `on_tap`, no `it114_*` edit/delete buttons).
    let tx_inserted = engine
        .execute_action(FfiActionRequest {
            island_id: "daily_ledger".to_string(),
            action_id: "create_tx".to_string(),
            active_view_id: "create_tx".to_string(),
            args: HashMap::new(),
            form_draft: HashMap::from([
                (
                    "title".to_string(),
                    FfiHolmValue::Text {
                        value: "午餐面条".to_string(),
                    },
                ),
                ("amount".to_string(), FfiHolmValue::Float { value: 28.0 }),
                (
                    "category".to_string(),
                    FfiHolmValue::Text {
                        value: "餐饮".to_string(),
                    },
                ),
                (
                    "kind".to_string(),
                    FfiHolmValue::Text {
                        value: "expense".to_string(),
                    },
                ),
                (
                    "spent_at".to_string(),
                    FfiHolmValue::TimestampMs { value: NOW_MS },
                ),
            ]),
            view_state: HashMap::new(),
            route_params: HashMap::new(),
            snapshot_seq: 2,
            now_ms: NOW_MS,
            tz_offset_secs: TZ_OFFSET_SECS,
        })
        .expect("insert ledger tx");
    assert!(tx_inserted.succeeded);

    let overview_ir = serde_json::json!({
        "ir_version": "1.0",
        "meta": {
            "island_id": "ledger_readonly_overview",
            "name": "收支只读总览",
            "icon": "chart.bar",
            "accent": "blue"
        },
        "schema": {
            "entities": {
                "transaction": {
                    "fields": {
                        "title": { "field_type": "text", "required": true },
                        "category": { "field_type": "text", "required": true },
                        "amount": { "field_type": "number", "required": true }
                    }
                }
            }
        },
        "queries": {
            "flow_list": {
                "source_island_id": "daily_ledger",
                "entity": "transaction",
                "aggregate": {},
                "compute": {}
            }
        },
        "views": {
            "home": {
                "id": "home",
                "type": "page",
                "title": "收支只读总览",
                "children": [
                    {
                        "id": "flow_sec",
                        "type": "section",
                        "title": "跨岛流水",
                        "children": [
                            {
                                "id": "flow_list",
                                "type": "list",
                                "data": "queries.flow_list",
                                "item_template": {
                                    "id": "flow_row",
                                    "type": "record_row",
                                    "title": "{{title}}",
                                    "subtitle": "{{category}}"
                                },
                                "empty_state": {
                                    "id": "flow_empty",
                                    "type": "empty_state",
                                    "title": "暂无记录"
                                }
                            }
                        ]
                    }
                ]
            }
        },
        "actions": {}
    })
    .to_string();

    let overview_id = engine
        .install_seed_if_empty(overview_ir)
        .expect("install cross-island overview");
    let overview_snap = engine
        .load_island_snapshot(
            overview_id,
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            3,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("load cross-island overview snapshot");

    assert!(
        !overview_snap
            .arena
            .nodes
            .iter()
            .any(|n| n.ir_node_id.starts_with("it114_")),
        "cross-island read-only list must not receive synthesized it114 buttons"
    );
    let flow_row = overview_snap
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "flow_row")
        .expect("cross-island flow_row rendered");
    match &flow_row.kind {
        FfiFlatNodeKind::RecordRow { title, on_tap, .. } => {
            assert_eq!(title, "午餐面条");
            assert!(on_tap.is_none(), "cross-island row must stay read-only");
        }
        other => panic!("expected RecordRow, got {other:?}"),
    }
}

/// Item 129 R2 regression: a pre-Item129 legacy R4 island already persisted in SQLite
/// must still allow deterministic FFI layout tweaks and theme-pack application without
/// failing Gate 2 `edit_form_missing_record_id` on untouched edit forms, while fresh
/// `install_seed_if_empty` remains strictly blocked.
#[test]
fn r2_pre_item129_legacy_r4_island_allows_ffi_layout_tweak_and_theme_pack() {
    use holm_ffi::{FfiLayoutTweakKind, FfiLayoutTweakRequest};

    let db_path = std::env::temp_dir().join(format!(
        "holm_r2_legacy_ffi_{}_{}.db",
        std::process::id(),
        NOW_MS
    ));
    let _ = std::fs::remove_file(&db_path);

    // 1. Fresh install via FFI stays strictly blocked by Gate 2 `edit_form_missing_record_id`.
    let fresh_engine = HolmEngine::open(db_path.to_string_lossy().to_string()).expect("open");
    let fresh_err = fresh_engine
        .install_seed_if_empty(r4_travel_ir())
        .expect_err("fresh install of raw R4 IR missing edit record_id must stay blocked");
    assert!(
        format!("{fresh_err:?}").contains("edit_form_missing_record_id"),
        "expected edit_form_missing_record_id, got {fresh_err:?}"
    );
    drop(fresh_engine);

    // 2. Seed pre-Item129 legacy island directly via HolmStorage (simulating upgraded user DB).
    {
        let storage = HolmStorage::open(&db_path).expect("open raw storage");
        storage
            .install_deterministic_seed(
                "travel_wishlist",
                "旅行愿望清单",
                &r4_travel_ir(),
                "pre-item129-seed",
                NOW_MS - 10_000,
            )
            .expect("seed legacy r4 island");
    }

    let engine = HolmEngine::open(db_path.to_string_lossy().to_string()).expect("reopen engine");

    // 3. Deterministic 0-second layout tweak (`MoveNodeDown` on `wish_stats`) succeeds.
    let tweak_res = engine
        .apply_layout_tweak(FfiLayoutTweakRequest {
            island_id: "travel_wishlist".to_string(),
            view_id: "home".to_string(),
            tweak: FfiLayoutTweakKind::MoveNodeDown {
                node_id: "wish_stats".to_string(),
            },
            now_ms: NOW_MS + 1000,
            tz_offset_secs: TZ_OFFSET_SECS,
        })
        .expect("apply_layout_tweak on pre-Item129 legacy island must succeed");
    assert!(!tweak_res.revision.rev_id.is_empty());

    // 4. Applying / clearing theme pack on the same pre-Item129 legacy island also succeeds.
    let cleared_rev = engine
        .clear_island_theme_pack("travel_wishlist".to_string(), NOW_MS + 2000)
        .expect("clear_island_theme_pack on pre-Item129 legacy island must succeed");
    assert!(!cleared_rev.rev_id.is_empty());

    drop(engine);
    let _ = std::fs::remove_file(&db_path);
}

#[test]
fn ffi_r5_f01_explicit_on_tap_row_synthesizes_checkin_edit_delete_and_executes_e2e() {
    let engine = HolmEngine::open_in_memory().expect("open in-memory engine");
    let island_id = engine
        .install_seed_if_empty(r5_e3_travel_ir())
        .expect("R5 E3 travel IR passes Gate 2 and installs cleanly");
    assert_eq!(island_id, "travel_wishlist");

    // 1. Insert one wish record (`visited = false`).
    let inserted = engine
        .execute_action(action_request(
            "add_wish",
            "new_wish",
            HashMap::new(),
            HashMap::from([
                (
                    "destination".to_string(),
                    FfiHolmValue::Text {
                        value: "京都".to_string(),
                    },
                ),
                (
                    "region".to_string(),
                    FfiHolmValue::Text {
                        value: "日本".to_string(),
                    },
                ),
                ("budget".to_string(), FfiHolmValue::Int { value: 12000 }),
                (
                    "season".to_string(),
                    FfiHolmValue::Text {
                        value: "全年".to_string(),
                    },
                ),
                (
                    "priority".to_string(),
                    FfiHolmValue::Text {
                        value: "中".to_string(),
                    },
                ),
                ("visited".to_string(), FfiHolmValue::Bool { value: false }),
                (
                    "note".to_string(),
                    FfiHolmValue::Text {
                        value: "清水寺".to_string(),
                    },
                ),
            ]),
            HashMap::new(),
            1,
        ))
        .expect("add_wish");
    assert!(inserted.succeeded);
    assert!(inserted
        .navigation
        .iter()
        .any(|n| matches!(n, FfiNavigationInstruction::Dismiss)));

    // 2. Load home snapshot: row preserves authored `on_tap -> open_edit` AND renders
    //    `it114_actions_wish` with Check-in, Edit (`open_edit`), and Delete buttons.
    let home = engine
        .load_island_snapshot(
            island_id.clone(),
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            2,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("load home snapshot");

    assert!(home
        .arena
        .nodes
        .iter()
        .any(|n| n.ir_node_id == "it114_actions_wish"));

    let row_node = home
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "auto_record_row_8")
        .expect("auto_record_row_8");
    let record_id = match &row_node.kind {
        FfiFlatNodeKind::RecordRow {
            title,
            subtitle,
            on_tap,
            ..
        } => {
            assert_eq!(title, "京都");
            assert_eq!(
                subtitle.as_deref(),
                Some("日本 · 最佳季节 全年 · 预算 12000 元")
            );
            let tap = on_tap.as_ref().expect("preserved on_tap");
            assert_eq!(tap.action, "open_edit");
            match tap.params.get("record_id") {
                Some(FfiHolmValue::Text { value }) => value.clone(),
                other => panic!("expected text record_id, got {other:?}"),
            }
        }
        other => panic!("expected RecordRow, got {other:?}"),
    };

    let checkin_btn = home
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "it114_checkin_btn_wish")
        .expect("it114_checkin_btn_wish");
    match &checkin_btn.kind {
        FfiFlatNodeKind::IconButton { label, action, .. } => {
            assert_eq!(label, "打卡");
            assert_eq!(action.action, "it114_checkin_wish");
        }
        other => panic!("expected IconButton, got {other:?}"),
    }

    let edit_btn = home
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "it114_edit_btn_wish")
        .expect("it114_edit_btn_wish");
    let edit_args = match &edit_btn.kind {
        FfiFlatNodeKind::IconButton { label, action, .. } => {
            assert_eq!(label, "编辑");
            assert_eq!(action.action, "open_edit");
            action.params.clone()
        }
        other => panic!("expected IconButton, got {other:?}"),
    };

    let delete_confirm = engine
        .get_action_confirm(island_id.clone(), "it114_delete_wish".to_string())
        .expect("get_action_confirm")
        .expect("destructive confirm");
    assert!(delete_confirm.destructive);

    // 3. Execute check-in over FFI -> `visited` flips to `true` in SQLite.
    let checked = engine
        .execute_action(action_request(
            "it114_checkin_wish",
            "home",
            HashMap::from([(
                "record_id".to_string(),
                FfiHolmValue::Text {
                    value: record_id.clone(),
                },
            )]),
            HashMap::new(),
            HashMap::new(),
            3,
        ))
        .expect("check-in");
    assert!(checked.succeeded);
    assert!(checked.toasts.iter().any(|t| t.message == "已打卡"));

    // 4. Open edit via `open_edit`, verify `visited == true` hydrated in `edit_wish_form`,
    //    and save updated budget via `edit_wish`.
    let opened = engine
        .execute_action(action_request(
            "open_edit",
            "home",
            edit_args,
            HashMap::new(),
            HashMap::new(),
            4,
        ))
        .expect("open_edit");
    assert!(opened.succeeded);

    let route_params = HashMap::from([(
        "record_id".to_string(),
        FfiHolmValue::Text {
            value: record_id.clone(),
        },
    )]);
    let edit_snap = engine
        .load_island_snapshot(
            island_id.clone(),
            "edit_wish".to_string(),
            HashMap::new(),
            route_params.clone(),
            5,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("load edit_wish snapshot");
    let form_node = edit_snap
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "edit_wish_form")
        .expect("edit_wish_form");
    match &form_node.kind {
        FfiFlatNodeKind::Form {
            record_id: rid,
            initial_values,
            ..
        } => {
            assert_eq!(rid.as_deref(), Some(record_id.as_str()));
            assert_eq!(
                initial_values.get("visited"),
                Some(&FfiHolmValue::Bool { value: true })
            );
        }
        other => panic!("expected Form, got {other:?}"),
    }

    let saved = engine
        .execute_action(action_request(
            "edit_wish",
            "edit_wish",
            HashMap::new(),
            HashMap::from([
                (
                    "destination".to_string(),
                    FfiHolmValue::Text {
                        value: "京都宇治".to_string(),
                    },
                ),
                (
                    "region".to_string(),
                    FfiHolmValue::Text {
                        value: "日本".to_string(),
                    },
                ),
                ("budget".to_string(), FfiHolmValue::Int { value: 15000 }),
                (
                    "season".to_string(),
                    FfiHolmValue::Text {
                        value: "秋".to_string(),
                    },
                ),
                (
                    "priority".to_string(),
                    FfiHolmValue::Text {
                        value: "高".to_string(),
                    },
                ),
                ("visited".to_string(), FfiHolmValue::Bool { value: true }),
                (
                    "note".to_string(),
                    FfiHolmValue::Text {
                        value: "红叶与抹茶".to_string(),
                    },
                ),
            ]),
            route_params,
            6,
        ))
        .expect("save edit_wish");
    assert!(saved.succeeded);
    assert!(saved.toasts.iter().any(|t| t.message == "已保存修改"));
    assert!(saved
        .navigation
        .iter()
        .any(|n| matches!(n, FfiNavigationInstruction::Dismiss)));

    let home_after_edit = engine
        .load_island_snapshot(
            island_id.clone(),
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            7,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("reload home after edit");
    let updated_row = home_after_edit
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "auto_record_row_8")
        .expect("updated row");
    match &updated_row.kind {
        FfiFlatNodeKind::RecordRow {
            title, subtitle, ..
        } => {
            assert_eq!(title, "京都宇治");
            assert_eq!(
                subtitle.as_deref(),
                Some("日本 · 最佳季节 秋 · 预算 15000 元")
            );
        }
        other => panic!("expected RecordRow, got {other:?}"),
    }

    // 5. Execute delete through FFI -> soft-delete succeeds and empty state renders.
    let deleted = engine
        .execute_action(action_request(
            "it114_delete_wish",
            "home",
            HashMap::from([(
                "record_id".to_string(),
                FfiHolmValue::Text { value: record_id },
            )]),
            HashMap::new(),
            HashMap::new(),
            8,
        ))
        .expect("delete wish");
    assert!(deleted.succeeded);
    assert!(deleted.had_delete);

    let home_empty = engine
        .load_island_snapshot(
            island_id,
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            9,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("empty home snapshot");
    assert!(home_empty
        .arena
        .nodes
        .iter()
        .any(|n| n.ir_node_id == "wish_list_view_empty"));
}
