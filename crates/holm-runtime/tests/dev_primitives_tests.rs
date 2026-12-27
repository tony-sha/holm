use std::collections::BTreeMap;

use holm_ir::{
    EntitySpec, FieldSpec, FieldType, IslandIr, IslandMeta, LogStreamStaticEntry, QuerySpec,
    SchemaSpec, ViewNode, ViewNodeKind, IR_VERSION_V1_1,
};
use holm_runtime::{
    build_resolved_arena, compute_text_diff, parse_json_tree, parse_raw_log_stream,
    parse_unified_diff, resolve_static_log_entries, DiffLineKind, EvalClock, FlatNodeKind,
    JsonValueKind, LogLevel,
};
use holm_storage::{HolmStorage, IndexSlotBinding};
use serde_json::Value;

fn make_dev_node(id: &str, kind: ViewNodeKind) -> ViewNode {
    ViewNode {
        id: id.to_string(),
        column: None,
        node_style: None,
        tone_expr: None,
        cross_filter: None,
        kind,
    }
}

#[test]
fn code_diff_unified_and_lcs_and_fallback_are_deterministic() {
    let unified = "--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -10,3 +10,4 @@\n let a = 1;\n-let b = 2;\n+let b = 3;\n+let c = 4;\n";
    let parsed = parse_unified_diff(unified, 120);
    assert_eq!(parsed.additions, 2);
    assert_eq!(parsed.deletions, 1);
    assert!(!parsed.truncated);
    assert_eq!(parsed.lines[0].kind, DiffLineKind::FileHeader);
    assert_eq!(parsed.lines[2].kind, DiffLineKind::HunkHeader);
    assert_eq!(parsed.lines[4].old_line, Some(11));
    assert_eq!(parsed.lines[5].new_line, Some(11));

    let lcs = compute_text_diff("a\nb\nc\n", "a\nx\nc\nd\n", 120);
    assert_eq!(lcs.additions, 2);
    assert_eq!(lcs.deletions, 1);
    assert!(!lcs.truncated);

    // Above 400-line LCS bound: falls back to deterministic block diff without OOM/hang.
    let big_before: String = (0..450).map(|i| format!("line_{i}\n")).collect();
    let big_after: String = (0..450)
        .map(|i| {
            if i == 220 {
                "line_220_changed\n".to_string()
            } else {
                format!("line_{i}\n")
            }
        })
        .collect();
    let big = compute_text_diff(&big_before, &big_after, 60);
    assert_eq!(big.additions, 1);
    assert_eq!(big.deletions, 1);
    assert!(big.truncated);
    assert_eq!(big.lines.len(), 60);
}

#[test]
fn log_stream_parses_groups_timestamps_levels_and_caps() {
    let raw = "::group::Gate 3 Shadow Dry-Run\n14:20:01 [INFO] Opening in-memory backup\n14:20:02 [OK] 14 rows replayed\n14:20:03 [WARN] P95 latency 92ms\n14:20:04 [ERROR] Timeout spike detected\n::endgroup::\n14:20:05 [DEBUG] Cleanup complete\n";
    let res = parse_raw_log_stream(raw, 200);
    assert_eq!(res.entries.len(), 5);
    assert_eq!(
        res.entries[0].group.as_deref(),
        Some("Gate 3 Shadow Dry-Run")
    );
    assert_eq!(res.entries[0].timestamp.as_deref(), Some("14:20:01"));
    assert_eq!(res.entries[1].level, LogLevel::Success);
    assert_eq!(res.entries[2].level, LogLevel::Warn);
    assert_eq!(res.entries[3].level, LogLevel::Error);
    assert_eq!(res.entries[4].group, None);
    assert_eq!(res.entries[4].level, LogLevel::Debug);
    assert_eq!(res.info_count, 2);
    assert_eq!(res.success_count, 1);
    assert_eq!(res.warn_count, 1);
    assert_eq!(res.error_count, 1);

    let static_entries = vec![LogStreamStaticEntry {
        timestamp: Some("12:00:00".to_string()),
        level: Some("pass".to_string()),
        group: Some("Suite".to_string()),
        message: "All checks green".to_string(),
        detail: Some("0 failures".to_string()),
    }];
    let sres = resolve_static_log_entries(&static_entries, 10);
    assert_eq!(sres.entries.len(), 1);
    assert_eq!(sres.entries[0].level, LogLevel::Success);
    assert_eq!(sres.entries[0].detail.as_deref(), Some("0 failures"));
}

#[test]
fn json_tree_flattens_sorted_keys_and_handles_invalid_json_safely() {
    let raw = r#"{"z_flag":true,"a_nested":{"count":42,"label":"pine"},"arr":[1,null]}"#;
    let tree = parse_json_tree(raw, 200);
    assert!(tree.parse_error.is_none());
    assert!(!tree.truncated);
    assert_eq!(tree.nodes[0].path, "$");
    assert_eq!(tree.nodes[0].value_kind, JsonValueKind::Object);
    // Keys must be deterministically sorted: a_nested, arr, z_flag
    let top_keys: Vec<&str> = tree
        .nodes
        .iter()
        .filter(|n| n.depth == 1)
        .filter_map(|n| n.key.as_deref())
        .collect();
    assert_eq!(top_keys, vec!["a_nested", "arr", "z_flag"]);

    let invalid = parse_json_tree("{not-valid-json", 200);
    assert!(invalid.parse_error.is_some());
    assert!(invalid.nodes.is_empty());
}

#[test]
fn dev_primitives_pass_gates_1_to_4_and_project_from_real_sqlite_queries() {
    let mut fields = BTreeMap::new();
    for name in ["diff_patch", "run_log", "payload_json"] {
        fields.insert(
            name.to_string(),
            FieldSpec {
                field_type: FieldType::Text,
                required: false,
                default: None,
                enum_values: None,
                enum_labels: None,
                min: None,
                max: None,
                index_slot: None,
                system: false,
                deprecated_at: None,
            },
        );
    }
    let mut entities = BTreeMap::new();
    entities.insert(
        "audit_item".to_string(),
        EntitySpec {
            label: Some("Audit".to_string()),
            fields,
        },
    );
    let mut queries = BTreeMap::new();
    queries.insert(
        "latest_audit".to_string(),
        QuerySpec {
            entity: "audit_item".to_string(),
            source_island_id: None,
            filter: None,
            group_by: None,
            group_alias: None,
            fill_empty_buckets: None,
            fallback_empty_label: None,
            aggregate: BTreeMap::new(),
            compute: BTreeMap::new(),
            order_by: None,
            limit: Some(1),
        },
    );

    let root = make_dev_node(
        "home_page",
        ViewNodeKind::Page {
            title: "Dev Workbench".to_string(),
            subtitle: None,
            desktop_layout: None,
            archetype: None,
            layout_explicit: false,
            toolbar: Vec::new(),
            children: vec![
                make_dev_node(
                    "cd_1",
                    ViewNodeKind::CodeDiff {
                        title: Some("Migration Diff".to_string()),
                        file_path: Some("src/db.rs".to_string()),
                        language: Some("rust".to_string()),
                        view_mode: Some("unified".to_string()),
                        source_query: Some("queries.latest_audit".to_string()),
                        diff_text: None,
                        before_text: None,
                        after_text: None,
                        diff_field: Some("diff_patch".to_string()),
                        before_field: None,
                        after_field: None,
                        file_path_field: None,
                        language_field: None,
                        max_lines: Some(120),
                        empty_message: None,
                    },
                ),
                make_dev_node(
                    "ls_1",
                    ViewNodeKind::LogStream {
                        title: Some("Run Trace".to_string()),
                        source_query: Some("queries.latest_audit".to_string()),
                        entries: Vec::new(),
                        raw_log: None,
                        log_field: Some("run_log".to_string()),
                        timestamp_field: None,
                        level_field: None,
                        group_field: None,
                        message_field: None,
                        detail_field: None,
                        default_collapsed: Some(false),
                        show_level_filter: Some(true),
                        max_lines: Some(200),
                        empty_message: None,
                    },
                ),
                make_dev_node(
                    "jt_1",
                    ViewNodeKind::JsonTree {
                        title: Some("Decision Payload".to_string()),
                        source_query: Some("queries.latest_audit".to_string()),
                        json_field: Some("payload_json".to_string()),
                        json_text: None,
                        initial_expand_depth: Some(2),
                        searchable: Some(true),
                        max_nodes: Some(200),
                        empty_message: None,
                    },
                ),
            ],
        },
    );

    let mut views = BTreeMap::new();
    views.insert("home".to_string(), root);

    let ir = IslandIr {
        ir_version: IR_VERSION_V1_1.to_string(),
        meta: IslandMeta {
            island_id: "dev_workbench".to_string(),
            name: "Dev Workbench".to_string(),
            description: None,
            icon: "sparkles".to_string(),
            accent: "pine".to_string(),
            capabilities: vec!["local_storage".to_string()],
            cover_attachment_id: None,
        },
        theme: None,
        integrations: None,
        schema: SchemaSpec { entities },
        state: BTreeMap::new(),
        queries,
        views,
        actions: BTreeMap::new(),
        reminders: Vec::new(),
    };

    let storage = HolmStorage::open_in_memory().expect("open storage");
    let ir_json = serde_json::to_string(&ir).expect("serialize ir");
    storage
        .create_island(
            "dev_workbench",
            "Dev Workbench",
            &ir_json,
            "init",
            1_700_000_000_000,
        )
        .expect("create island");

    let mut rec = BTreeMap::new();
    rec.insert(
        "diff_patch".to_string(),
        Value::String("@@ -1,1 +1,2 @@\n-old\n+new\n+extra\n".to_string()),
    );
    rec.insert(
        "run_log".to_string(),
        Value::String("12:00:01 [OK] Passed all 41 primitives".to_string()),
    );
    rec.insert(
        "payload_json".to_string(),
        Value::String(r#"{"channel":"canary","rollout_pct":10}"#.to_string()),
    );
    storage
        .insert_record(
            "dev_workbench",
            "audit_item",
            1,
            rec,
            &IndexSlotBinding::default(),
            1_700_000_001_000,
        )
        .expect("insert record");

    let arena = build_resolved_arena(
        &ir,
        &storage,
        "dev_workbench",
        "home",
        &BTreeMap::new(),
        &BTreeMap::new(),
        EvalClock::new(1_700_000_002_000, 0),
        1,
        None,
    )
    .expect("build arena");

    let mut saw_diff = false;
    let mut saw_log = false;
    let mut saw_json = false;
    for node in &arena.nodes {
        match &node.kind {
            FlatNodeKind::CodeDiff {
                additions,
                deletions,
                lines,
                ..
            } => {
                assert_eq!(*additions, 2);
                assert_eq!(*deletions, 1);
                assert_eq!(lines.len(), 4);
                saw_diff = true;
            }
            FlatNodeKind::LogStream {
                entries,
                success_count,
                ..
            } => {
                assert_eq!(entries.len(), 1);
                assert_eq!(*success_count, 1);
                saw_log = true;
            }
            FlatNodeKind::JsonTree {
                nodes, parse_error, ..
            } => {
                assert!(parse_error.is_none());
                assert_eq!(nodes.len(), 3);
                saw_json = true;
            }
            _ => {}
        }
    }
    assert!(saw_diff && saw_log && saw_json);
}

#[test]
fn v12_node_graph_kahn_layers_and_cycle_fallback() {
    use holm_ir::{IntervalTrackEntry, NodeGraphEdge, NodeGraphNode};
    use holm_runtime::{resolve_interval_track, resolve_node_graph};

    let nodes = vec![
        NodeGraphNode {
            id: "a".into(),
            label: "Input".into(),
            subtitle: None,
            group: None,
            status: Some("healthy".into()),
            detail: None,
            badges: vec![],
        },
        NodeGraphNode {
            id: "b".into(),
            label: "Process".into(),
            subtitle: None,
            group: None,
            status: Some("active".into()),
            detail: None,
            badges: vec![],
        },
        NodeGraphNode {
            id: "c".into(),
            label: "Output".into(),
            subtitle: None,
            group: None,
            status: Some("idle".into()),
            detail: None,
            badges: vec![],
        },
    ];
    let edges = vec![
        NodeGraphEdge {
            from: "a".into(),
            to: "b".into(),
            label: None,
            style: None,
        },
        NodeGraphEdge {
            from: "b".into(),
            to: "c".into(),
            label: Some("emit".into()),
            style: Some("dashed".into()),
        },
    ];
    let (rnodes, redges, layer_count) = resolve_node_graph(&nodes, &edges);
    assert_eq!(layer_count, 3);
    assert_eq!(rnodes[0].layer, 0);
    assert_eq!(rnodes[1].layer, 1);
    assert_eq!(rnodes[2].layer, 2);
    assert_eq!(redges[1].style, "dashed");

    // Cycle fallback stays deterministic and never loops forever.
    let cyc_edges = vec![
        NodeGraphEdge {
            from: "a".into(),
            to: "b".into(),
            label: None,
            style: None,
        },
        NodeGraphEdge {
            from: "b".into(),
            to: "a".into(),
            label: None,
            style: None,
        },
    ];
    let (cnodes, _, clayers) = resolve_node_graph(&nodes, &cyc_edges);
    assert_eq!(cnodes.len(), 3);
    assert!(clayers >= 1);

    // IntervalTrack auto total_ms & depth.
    let entries = vec![
        IntervalTrackEntry {
            id: "root".into(),
            parent_id: None,
            lane: Some("main".into()),
            label: "Pipeline".into(),
            start_ms: 0,
            duration_ms: 800,
            status: Some("ok".into()),
            metric_badge: None,
            detail: None,
        },
        IntervalTrackEntry {
            id: "child".into(),
            parent_id: Some("root".into()),
            lane: Some("main".into()),
            label: "Compile".into(),
            start_ms: 100,
            duration_ms: 900,
            status: Some("running".into()),
            metric_badge: None,
            detail: None,
        },
    ];
    let (resolved, total_ms) = resolve_interval_track(&entries, None);
    assert_eq!(total_ms, 1000);
    assert!(resolved[0].has_children);
    assert_eq!(resolved[0].depth, 0);
    assert_eq!(resolved[1].depth, 1);
}
