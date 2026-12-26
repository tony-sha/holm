use holm_ir::{
    apply_patch_bundle, diff_ir, ActionStep, ChangeScope, ContainerSlot, DesktopColumn,
    DesktopLayout, FieldSpec, FieldType, FormMode, HolmValue, IslandIr, NodeDiffKind, PatchBundle,
    PatchErrorCode, PatchOp, PositionAnchor, ShapeOutput, ViewNode, ViewNodeKind, IR_VERSION_V1_0,
};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

fn load_seed(name: &str) -> IslandIr {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let seed_path = manifest_dir.join("../../seeds").join(name);
    let raw = std::fs::read_to_string(&seed_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", seed_path.display()));
    serde_json::from_str::<IslandIr>(&raw)
        .unwrap_or_else(|e| panic!("failed to deserialize {}: {e}", seed_path.display()))
}

fn assert_seed_invariants(ir: &IslandIr) {
    assert_eq!(ir.ir_version, IR_VERSION_V1_0);
    assert!(ir.views.contains_key("home"), "island must have home view");

    // Verify globally unique ViewNode IDs and Form/List invariants.
    let mut all_ids = HashSet::new();
    for (view_id, root) in &ir.views {
        for id in root.collect_subtree_ids() {
            assert!(
                all_ids.insert(id.clone()),
                "duplicate node id '{id}' in view '{view_id}'"
            );
        }
        check_view_node_invariants(ir, root);
    }

    // Verify round-trip and deterministic BTreeMap serialization.
    let json1 = serde_json::to_string_pretty(ir).expect("serialize 1");
    let reparsed: IslandIr = serde_json::from_str(&json1).expect("reparse");
    assert_eq!(&reparsed, ir);
    let json2 = serde_json::to_string_pretty(&reparsed).expect("serialize 2");
    assert_eq!(json1, json2, "BTreeMap serialization must be deterministic");
}

fn check_view_node_invariants(ir: &IslandIr, node: &ViewNode) {
    if let ViewNodeKind::Form {
        entity,
        mode: FormMode::Create,
        submit_action,
        children,
        ..
    } = &node.kind
    {
        let ent = ir
            .schema
            .entities
            .get(entity)
            .unwrap_or_else(|| panic!("unknown form entity '{entity}'"));
        let covered_fields: HashSet<&str> = children
            .iter()
            .filter_map(|c| match &c.kind {
                ViewNodeKind::FieldInput { field, .. } => Some(field.as_str()),
                _ => None,
            })
            .collect();
        for (field_name, field_spec) in &ent.fields {
            if field_spec.required
                && field_spec.default.is_none()
                && !field_spec.system
                && !covered_fields.contains(field_name.as_str())
                && !seed_action_provides_non_null(ir, submit_action, entity, field_name)
            {
                panic!(
                    "Create form '{}' must cover required field '{entity}.{field_name}'",
                    node.id
                );
            }
        }
    }

    for (_, child) in node.all_child_nodes() {
        check_view_node_invariants(ir, child);
    }
}

fn seed_action_provides_non_null(
    ir: &IslandIr,
    submit_action: &str,
    entity: &str,
    field_name: &str,
) -> bool {
    let Some(action) = ir.actions.get(submit_action) else {
        return false;
    };
    fn steps_have(steps: &[ActionStep], entity: &str, field_name: &str) -> bool {
        for step in steps {
            match step {
                ActionStep::InsertRecord {
                    entity: e, data, ..
                } if e == entity => {
                    if let Some(expr) = data.get(field_name) {
                        if lexical_expr_guaranteed_non_null(expr) {
                            return true;
                        }
                    }
                }
                ActionStep::Branch {
                    then, else_steps, ..
                } if (steps_have(then, entity, field_name)
                    || steps_have(else_steps, entity, field_name)) =>
                {
                    return true;
                }
                _ => {}
            }
        }
        false
    }
    steps_have(&action.steps, entity, field_name)
}

fn lexical_expr_guaranteed_non_null(raw: &str) -> bool {
    let s = raw.trim();
    let s = s
        .strip_prefix("{{")
        .and_then(|x| x.strip_suffix("}}"))
        .map(str::trim)
        .unwrap_or(s);
    if s.is_empty() || s == "null" {
        return false;
    }
    if s == "now()" || s == "today()" || s == "true" || s == "false" {
        return true;
    }
    if s.parse::<f64>().is_ok() {
        return true;
    }
    if (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
        || (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
    {
        return true;
    }
    if let Some(inner) = s
        .strip_prefix("coalesce(")
        .and_then(|x| x.strip_suffix(')'))
    {
        return split_top_level_args(inner)
            .iter()
            .any(|arg| lexical_expr_guaranteed_non_null(arg));
    }
    if let Some(inner) = s.strip_prefix("if(").and_then(|x| x.strip_suffix(')')) {
        let args = split_top_level_args(inner);
        return args.len() == 3
            && lexical_expr_guaranteed_non_null(args[1])
            && lexical_expr_guaranteed_non_null(args[2]);
    }
    false
}

fn split_top_level_args(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut in_quote: Option<char> = None;
    let mut start = 0usize;
    for (i, ch) in s.char_indices() {
        if let Some(q) = in_quote {
            if ch == q {
                in_quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => in_quote = Some(ch),
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(s[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(s[start..].trim());
    parts
}

#[test]
fn seeds_deserialize_and_roundtrip_strictly() {
    let caffeine = load_seed("caffeine_tracker.json");
    assert_seed_invariants(&caffeine);
    assert!(caffeine.queries["today_summary"].aggregate["active_mg"].contains("hours_since"));
    assert!(caffeine.queries["last_7_days"].fill_empty_buckets.is_some());
    assert!(caffeine.actions["delete_entry"].confirm.is_some());

    let ledger = load_seed("daily_ledger.json");
    assert_seed_invariants(&ledger);
    assert!(ledger.state.contains_key("month_offset"));
    assert!(ledger.queries["category_breakdown"].compute["share"]
        .contains("queries.month_total.expense_total"));
    assert!(ledger.views["home"]
        .find_node("ledger_search_bar")
        .is_some());
    let category_row = ledger.views["home"]
        .find_node("row_category_share")
        .expect("category row");
    assert!(matches!(
        &category_row.kind,
        ViewNodeKind::RecordRow {
            progress: Some(_),
            ..
        }
    ));

    let habit = load_seed("habit_pulse.json");
    assert_seed_invariants(&habit);
    assert!(habit.queries["habit_summary"].aggregate["streak_days"].contains("streak(checked_at)"));
    assert!(habit.actions["toggle_today_checkin"]
        .steps
        .iter()
        .any(|s| matches!(s, ActionStep::Branch { .. })));
}

#[test]
fn shape_output_serde_roundtrip() {
    let caffeine = load_seed("caffeine_tracker.json");
    let create_out = ShapeOutput::CreateIsland(caffeine.clone());
    let json = serde_json::to_string(&create_out).expect("serialize CreateIsland");
    let parsed: ShapeOutput = serde_json::from_str(&json).expect("deserialize CreateIsland");
    assert_eq!(parsed, create_out);

    let mut patch_map = Map::new();
    patch_map.insert("subtitle".to_owned(), json!("新副标题"));
    let bundle = PatchBundle {
        summary: "更新卡片副标题".to_owned(),
        ops: vec![PatchOp::UiUpdateNode {
            view_id: "home".to_owned(),
            node_id: "card_active_mg".to_owned(),
            props_patch: patch_map,
        }],
    };
    let patch_out = ShapeOutput::Patch(bundle);
    let p_json = serde_json::to_string(&patch_out).expect("serialize Patch");
    let p_parsed: ShapeOutput = serde_json::from_str(&p_json).expect("deserialize Patch");
    assert_eq!(p_parsed, patch_out);
}

#[test]
fn patch_applies_segment_and_view_topological_order() {
    let caffeine = load_seed("caffeine_tracker.json");

    let mut meta_patch = Map::new();
    meta_patch.insert("accent".to_owned(), json!("coral"));

    // Deliberately put dependent ops in reverse order:
    // - view op inserting child under `sec_extra` before `sec_extra` itself is inserted
    // - view op inserting `chip_tea` AFTER `chip_matcha` before `chip_matcha` is inserted
    // - schema/state/query/action/meta ops at the end
    let bundle = PatchBundle {
        summary: "添加绿茶快捷项并新增洞察区块".to_owned(),
        ops: vec![
            PatchOp::UiInsertNode {
                view_id: "home".to_owned(),
                parent_id: "sec_extra".to_owned(),
                slot: None,
                anchor: PositionAnchor::Append,
                node: ViewNode {
                    id: "text_extra_tip".to_owned(),
                    column: None,
                    kind: ViewNodeKind::Text {
                        content: "下午 2 点后建议改喝低因茶".to_owned(),
                        style: None,
                        tone: None,
                    },
                    cross_filter: None,
                    node_style: None,
                    tone_expr: None,
                },
            },
            PatchOp::UiInsertNode {
                view_id: "home".to_owned(),
                parent_id: "home_page".to_owned(),
                slot: Some(ContainerSlot::Children),
                anchor: PositionAnchor::Append,
                node: ViewNode {
                    id: "sec_extra".to_owned(),
                    column: None,
                    kind: ViewNodeKind::Section {
                        title: Some("作息建议".to_owned()),
                        subtitle: None,
                        children: vec![],
                        variant: None,
                    },
                    cross_filter: None,
                    node_style: None,
                    tone_expr: None,
                },
            },
            PatchOp::UiInsertNode {
                view_id: "home".to_owned(),
                parent_id: "quick_chips".to_owned(),
                slot: None,
                anchor: PositionAnchor::After {
                    sibling_id: "chip_matcha".to_owned(),
                },
                node: ViewNode {
                    id: "chip_oolong".to_owned(),
                    column: None,
                    kind: ViewNodeKind::ChipItem {
                        label: "乌龙茶 +35mg".to_owned(),
                        icon: None,
                        active: None,
                        tone: None,
                        action: holm_ir::ActionBinding {
                            action: "quick_add".to_owned(),
                            params: BTreeMap::from([
                                ("drink".to_owned(), "乌龙茶".to_owned()),
                                ("mg".to_owned(), "35".to_owned()),
                                ("size_ml".to_owned(), "350".to_owned()),
                            ]),
                        },
                    },
                    cross_filter: None,
                    node_style: None,
                    tone_expr: None,
                },
            },
            PatchOp::UiInsertNode {
                view_id: "home".to_owned(),
                parent_id: "quick_chips".to_owned(),
                slot: None,
                anchor: PositionAnchor::Before {
                    sibling_id: "chip_latte".to_owned(),
                },
                node: ViewNode {
                    id: "chip_matcha".to_owned(),
                    column: None,
                    kind: ViewNodeKind::ChipItem {
                        label: "抹茶 +50mg".to_owned(),
                        icon: None,
                        active: None,
                        tone: None,
                        action: holm_ir::ActionBinding {
                            action: "quick_add".to_owned(),
                            params: BTreeMap::from([
                                ("drink".to_owned(), "抹茶".to_owned()),
                                ("mg".to_owned(), "50".to_owned()),
                                ("size_ml".to_owned(), "250".to_owned()),
                            ]),
                        },
                    },
                    cross_filter: None,
                    node_style: None,
                    tone_expr: None,
                },
            },
            PatchOp::SchemaAddField {
                entity: "entry".to_owned(),
                field: "caffeine_source".to_owned(),
                spec: FieldSpec {
                    field_type: FieldType::Text,
                    required: false,
                    default: Some(HolmValue::Text("coffee".to_owned())),
                    min: None,
                    max: None,
                    enum_values: None,
                    enum_labels: None,
                    index_slot: None,
                    deprecated_at: None,
                    system: false,
                },
            },
            PatchOp::MetaUpdate { patch: meta_patch },
        ],
    };

    let patched = apply_patch_bundle(&caffeine, &bundle).expect("patch should apply cleanly");
    assert_eq!(patched.meta.accent, "coral");
    assert!(patched.schema.entities["entry"]
        .fields
        .contains_key("caffeine_source"));

    let chips = patched.views["home"]
        .find_node("quick_chips")
        .expect("quick_chips");
    let chip_ids: Vec<&str> = match &chips.kind {
        ViewNodeKind::ActionChips { children, .. } => {
            children.iter().map(|c| c.id.as_str()).collect()
        }
        _ => unreachable!(),
    };
    assert_eq!(
        chip_ids,
        vec![
            "chip_espresso",
            "chip_americano",
            "chip_matcha",
            "chip_oolong",
            "chip_latte"
        ]
    );
    assert!(patched.views["home"].find_node("text_extra_tip").is_some());

    let diff = diff_ir(&caffeine, &patched);
    assert_eq!(diff.node_diffs["sec_extra"].kind, NodeDiffKind::Added);
    assert_eq!(diff.node_diffs["chip_matcha"].kind, NodeDiffKind::Added);
    assert_eq!(diff.node_diffs["chip_oolong"].kind, NodeDiffKind::Added);
    // Existing sibling `chip_latte` must NOT be flagged as Moved just because siblings were inserted before it.
    assert!(!diff.node_diffs.contains_key("chip_latte"));
    assert!(diff
        .summary_items
        .iter()
        .any(|s| s.scope == ChangeScope::Schema && s.target_id == "entry.caffeine_source"));
}

#[test]
fn patch_orders_anchor_and_move_before_remove() {
    let caffeine = load_seed("caffeine_tracker.json");

    // 1. Insert `chip_cold_brew` BEFORE `chip_americano`
    // 2. Remove `chip_americano` (even though listed first!)
    // 3. Move `card_today_total` into `sec_quick_add` before removing `today_metrics`
    let bundle = PatchBundle {
        summary: "替换冰美式芯片并移动今日累计卡片".to_owned(),
        ops: vec![
            PatchOp::UiRemoveNode {
                view_id: "home".to_owned(),
                node_id: "chip_americano".to_owned(),
            },
            PatchOp::UiInsertNode {
                view_id: "home".to_owned(),
                parent_id: "quick_chips".to_owned(),
                slot: None,
                anchor: PositionAnchor::Before {
                    sibling_id: "chip_americano".to_owned(),
                },
                node: ViewNode {
                    id: "chip_cold_brew".to_owned(),
                    column: None,
                    kind: ViewNodeKind::ChipItem {
                        label: "冷萃 +150mg".to_owned(),
                        icon: None,
                        active: None,
                        tone: None,
                        action: holm_ir::ActionBinding {
                            action: "quick_add".to_owned(),
                            params: BTreeMap::new(),
                        },
                    },
                    cross_filter: None,
                    node_style: None,
                    tone_expr: None,
                },
            },
            PatchOp::UiRemoveNode {
                view_id: "home".to_owned(),
                node_id: "today_metrics".to_owned(),
            },
            PatchOp::UiMoveNode {
                view_id: "home".to_owned(),
                node_id: "card_today_total".to_owned(),
                target_parent_id: "sec_quick_add".to_owned(),
                slot: None,
                anchor: PositionAnchor::Prepend,
            },
        ],
    };

    let patched = apply_patch_bundle(&caffeine, &bundle).expect("ordered before remove");
    let chips = patched.views["home"].find_node("quick_chips").unwrap();
    let chip_ids: Vec<&str> = match &chips.kind {
        ViewNodeKind::ActionChips { children, .. } => {
            children.iter().map(|c| c.id.as_str()).collect()
        }
        _ => unreachable!(),
    };
    assert_eq!(
        chip_ids,
        vec!["chip_espresso", "chip_cold_brew", "chip_latte"]
    );
    assert!(patched.views["home"].find_node("today_metrics").is_none());
    assert!(patched.views["home"]
        .find_node("card_today_total")
        .is_some());

    let diff = diff_ir(&caffeine, &patched);
    assert_eq!(diff.node_diffs["chip_cold_brew"].kind, NodeDiffKind::Added);
    assert_eq!(
        diff.node_diffs["chip_americano"].kind,
        NodeDiffKind::Removed
    );
    assert_eq!(
        diff.node_diffs["card_today_total"].kind,
        NodeDiffKind::Moved
    );
    assert_eq!(
        diff.node_diffs["card_active_mg"].kind,
        NodeDiffKind::Removed
    );
}

#[test]
fn patch_rejects_structural_array_in_update_and_cycles_without_panic() {
    let caffeine = load_seed("caffeine_tracker.json");

    // 1. Forbidden structural field `children` in ui.update_node
    let mut bad_patch = Map::new();
    bad_patch.insert("children".to_owned(), json!([]));
    let bundle = PatchBundle {
        summary: "forbidden array replace".to_owned(),
        ops: vec![PatchOp::UiUpdateNode {
            view_id: "home".to_owned(),
            node_id: "quick_chips".to_owned(),
            props_patch: bad_patch,
        }],
    };
    let diags = apply_patch_bundle(&caffeine, &bundle).unwrap_err();
    assert_eq!(diags[0].code, PatchErrorCode::ForbiddenPatchField);

    // 2. Cycle in view ops
    let cycle_bundle = PatchBundle {
        summary: "cycle".to_owned(),
        ops: vec![
            PatchOp::UiInsertNode {
                view_id: "home".to_owned(),
                parent_id: "node_b".to_owned(),
                slot: None,
                anchor: PositionAnchor::Append,
                node: ViewNode {
                    id: "node_a".to_owned(),
                    column: None,
                    kind: ViewNodeKind::Section {
                        title: None,
                        subtitle: None,
                        children: vec![],
                        variant: None,
                    },
                    cross_filter: None,
                    node_style: None,
                    tone_expr: None,
                },
            },
            PatchOp::UiInsertNode {
                view_id: "home".to_owned(),
                parent_id: "node_a".to_owned(),
                slot: None,
                anchor: PositionAnchor::Append,
                node: ViewNode {
                    id: "node_b".to_owned(),
                    column: None,
                    kind: ViewNodeKind::Section {
                        title: None,
                        subtitle: None,
                        children: vec![],
                        variant: None,
                    },
                    cross_filter: None,
                    node_style: None,
                    tone_expr: None,
                },
            },
        ],
    };
    let cycle_diags = apply_patch_bundle(&caffeine, &cycle_bundle).unwrap_err();
    assert_eq!(cycle_diags[0].code, PatchErrorCode::CycleInViewOps);

    // 3. Moving node into its own descendant
    let bad_move = PatchBundle {
        summary: "self move".to_owned(),
        ops: vec![PatchOp::UiMoveNode {
            view_id: "home".to_owned(),
            node_id: "sec_quick_add".to_owned(),
            target_parent_id: "quick_chips".to_owned(),
            slot: None,
            anchor: PositionAnchor::Append,
        }],
    };
    let move_diags = apply_patch_bundle(&caffeine, &bad_move).unwrap_err();
    assert_eq!(move_diags[0].code, PatchErrorCode::InvalidMoveTarget);
}

#[test]
fn patch_supports_toolbar_slot_replace_and_rfc7396_null_removal() {
    let ledger = load_seed("daily_ledger.json");

    let mut patch_map = Map::new();
    patch_map.insert("subtitle".to_owned(), Value::Null);
    patch_map.insert("title".to_owned(), json!("我的账本"));

    let bundle = PatchBundle {
        summary: "更新首页标题、替换搜索栏并新增工具栏按钮".to_owned(),
        ops: vec![
            PatchOp::UiUpdateNode {
                view_id: "home".to_owned(),
                node_id: "ledger_home_page".to_owned(),
                props_patch: patch_map,
            },
            PatchOp::UiInsertNode {
                view_id: "home".to_owned(),
                parent_id: "ledger_home_page".to_owned(),
                slot: Some(ContainerSlot::Toolbar),
                anchor: PositionAnchor::Before {
                    sibling_id: "toolbar_add_tx".to_owned(),
                },
                node: ViewNode {
                    id: "toolbar_reset_month".to_owned(),
                    column: None,
                    kind: ViewNodeKind::IconButton {
                        icon: "calendar".to_owned(),
                        label: "回到本月".to_owned(),
                        shortcut: None,
                        disabled: None,
                        action: holm_ir::ActionBinding {
                            action: "prev_month".to_owned(),
                            params: BTreeMap::new(),
                        },
                    },
                    cross_filter: None,
                    node_style: None,
                    tone_expr: None,
                },
            },
            PatchOp::UiReplaceNode {
                view_id: "home".to_owned(),
                node_id: "ledger_search_bar".to_owned(),
                new_node: ViewNode {
                    id: "ledger_search_bar".to_owned(),
                    column: None,
                    kind: ViewNodeKind::Text {
                        content: "本月账单汇总".to_owned(),
                        style: Some(holm_ir::TextStyle::Subheadline),
                        tone: None,
                    },
                    cross_filter: None,
                    node_style: None,
                    tone_expr: None,
                },
            },
        ],
    };

    let patched = apply_patch_bundle(&ledger, &bundle).expect("toolbar & replace");
    match &patched.views["home"].kind {
        ViewNodeKind::Page {
            title,
            subtitle,
            toolbar,
            ..
        } => {
            assert_eq!(title, "我的账本");
            assert_eq!(subtitle, &None);
            let toolbar_ids: Vec<&str> = toolbar.iter().map(|n| n.id.as_str()).collect();
            assert_eq!(
                toolbar_ids,
                vec![
                    "toolbar_prev_month",
                    "toolbar_next_month",
                    "toolbar_reset_month",
                    "toolbar_add_tx"
                ]
            );
        }
        _ => unreachable!(),
    }

    let diff = diff_ir(&ledger, &patched);
    assert_eq!(
        diff.node_diffs["ledger_home_page"].kind,
        NodeDiffKind::Modified
    );
    assert_eq!(
        diff.node_diffs["toolbar_reset_month"].kind,
        NodeDiffKind::Added
    );
    assert_eq!(
        diff.node_diffs["ledger_search_bar"].kind,
        NodeDiffKind::Modified
    );
}

#[test]
fn desktop_layout_aliases_view_node_column_and_integrations_object_compat() {
    // 1. DesktopLayout parses "two_column", "split", and legacy/external "split_2col".
    let two_col: DesktopLayout = serde_json::from_str(r#""two_column""#).unwrap();
    let split: DesktopLayout = serde_json::from_str(r#""split""#).unwrap();
    let split_2col: DesktopLayout = serde_json::from_str(r#""split_2col""#).unwrap();
    assert_eq!(two_col, DesktopLayout::TwoColumn);
    assert_eq!(split, DesktopLayout::Split);
    assert_eq!(split_2col, DesktopLayout::TwoColumn);

    // 2. ViewNode.column defaults to None when omitted and deserializes left/right/full.
    let node_no_col: ViewNode =
        serde_json::from_str(r#"{"id":"sec_1","type":"section","children":[]}"#).unwrap();
    assert_eq!(node_no_col.column, None);

    let node_full: ViewNode =
        serde_json::from_str(r#"{"id":"sec_2","column":"full","type":"section","children":[]}"#)
            .unwrap();
    assert_eq!(node_full.column, Some(DesktopColumn::Full));

    // 3. ui.update_node allows setting column to left/right/full, clearing with null, and rejects invalid values.
    let caffeine = load_seed("caffeine_tracker.json");
    let set_col = PatchBundle {
        summary: "设置快捷打卡通栏".to_owned(),
        ops: vec![PatchOp::UiUpdateNode {
            view_id: "home".to_owned(),
            node_id: "sec_quick_add".to_owned(),
            props_patch: Map::from_iter([("column".to_owned(), json!("full"))]),
        }],
    };
    let patched = apply_patch_bundle(&caffeine, &set_col).expect("column update should succeed");
    assert_eq!(
        patched.views["home"]
            .find_node("sec_quick_add")
            .unwrap()
            .column,
        Some(DesktopColumn::Full)
    );
    let diff = diff_ir(&caffeine, &patched);
    assert_eq!(
        diff.node_diffs["sec_quick_add"].kind,
        NodeDiffKind::Modified
    );

    let clear_col = PatchBundle {
        summary: "清除显式列提示".to_owned(),
        ops: vec![PatchOp::UiUpdateNode {
            view_id: "home".to_owned(),
            node_id: "sec_quick_add".to_owned(),
            props_patch: Map::from_iter([("column".to_owned(), Value::Null)]),
        }],
    };
    let cleared = apply_patch_bundle(&patched, &clear_col).expect("null column clears hint");
    assert_eq!(
        cleared.views["home"]
            .find_node("sec_quick_add")
            .unwrap()
            .column,
        None
    );

    let bad_col = PatchBundle {
        summary: "非法列值".to_owned(),
        ops: vec![PatchOp::UiUpdateNode {
            view_id: "home".to_owned(),
            node_id: "sec_quick_add".to_owned(),
            props_patch: Map::from_iter([("column".to_owned(), json!("center"))]),
        }],
    };
    let bad_diags = apply_patch_bundle(&caffeine, &bad_col).unwrap_err();
    assert_eq!(
        bad_diags[0].code,
        PatchErrorCode::PatchDeserializationFailed
    );

    // 4. IslandIr.integrations accepts inline JSON object, JSON string, or null.
    assert!(caffeine.integrations.is_some());
    let caffeine_from_string_integrations = {
        let pretty = serde_json::to_string_pretty(&caffeine).unwrap();
        serde_json::from_str::<IslandIr>(&pretty).unwrap()
    };
    assert_eq!(
        caffeine_from_string_integrations.integrations,
        caffeine.integrations
    );

    let mut raw_null_val: Value = serde_json::from_str(
        &std::fs::read_to_string(
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../seeds/daily_ledger.json"),
        )
        .unwrap(),
    )
    .unwrap();
    raw_null_val["integrations"] = Value::Null;
    let ledger_null: IslandIr = serde_json::from_value(raw_null_val).unwrap();
    assert_eq!(ledger_null.integrations, None);
}
