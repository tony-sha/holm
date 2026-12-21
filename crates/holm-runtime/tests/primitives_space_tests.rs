pub use holm_runtime::{arena, value};

#[path = "../src/primitives_space.rs"]
mod primitives_space;

use std::collections::BTreeMap;

use holm_expr::{EvalClock, RowEvalContext};
use holm_ir::{HolmValue, IslandIr, Tone};
use holm_runtime::arena::ResolvedActionBinding;
use primitives_space::{
    build_cover_seed, build_kanban_move_params, clamp_cover_shelf_columns,
    deterministic_cover_hash, evaluate_cover_shelf, evaluate_kanban_board, evaluate_quadrant_board,
    is_valid_attachment_id, normalize_axis_value, CoverShelfEvalInput, KanbanBoardEvalInput,
    QuadrantBoardEvalInput, DEFAULT_QUADRANT_LABELS_EN, DEFAULT_QUADRANT_LABELS_ZH,
};

fn base_ctx() -> RowEvalContext {
    RowEvalContext::new(EvalClock::new(1_760_000_000_000, 0))
}

fn vinyl_ir() -> IslandIr {
    let raw = include_str!("../../../site/gallery/specs/vinyl_shelf.zh.json");
    serde_json::from_str(raw).expect("valid vinyl_shelf.zh.json")
}

#[test]
fn cover_shelf_handles_empty_rows_and_validates_attachment_ids() {
    let empty = evaluate_cover_shelf(
        &CoverShelfEvalInput {
            rows: &[],
            title: "{{item.title}}",
            subtitle: Some("{{item.artist}}"),
            cover_field: Some("cover_id"),
            badge: Some("{{item.rating}}★"),
            progress: Some("item.progress"),
            columns: Some(9),
            tone: Some(Tone::Accent),
        },
        &base_ctx(),
        Some("indigo"),
        |_, _| None,
    );
    assert!(empty.is_empty);
    assert_eq!(empty.columns, 5);
    assert!(empty.items.is_empty());

    let valid_sha = "a".repeat(64);
    assert!(is_valid_attachment_id(&valid_sha));
    assert!(!is_valid_attachment_id(&format!(
        "holm-media://{valid_sha}"
    )));
    assert!(!is_valid_attachment_id(&"A".repeat(64)));
    assert_eq!(clamp_cover_shelf_columns(Some(1)), 2);
    assert_eq!(clamp_cover_shelf_columns(None), 3);

    let mut row1 = BTreeMap::new();
    row1.insert("id".to_string(), HolmValue::Text("rec_1".to_string()));
    row1.insert(
        "title".to_string(),
        HolmValue::Text("Kind of Blue".to_string()),
    );
    row1.insert(
        "artist".to_string(),
        HolmValue::Text("Miles Davis".to_string()),
    );
    row1.insert("cover_id".to_string(), HolmValue::Text(valid_sha.clone()));
    row1.insert("rating".to_string(), HolmValue::Float(5.0));
    row1.insert("progress".to_string(), HolmValue::Float(1.8));

    let mut row2 = BTreeMap::new();
    row2.insert("id".to_string(), HolmValue::Text("rec_2".to_string()));
    row2.insert(
        "title".to_string(),
        HolmValue::Text("Invalid Prefix".to_string()),
    );
    row2.insert(
        "cover_id".to_string(),
        HolmValue::Text(format!("holm-media://{valid_sha}")),
    );
    row2.insert("progress".to_string(), HolmValue::Float(f64::NAN));

    let shelf = evaluate_cover_shelf(
        &CoverShelfEvalInput {
            rows: &[row1, row2],
            title: "{{item.title}}",
            subtitle: Some("{{item.artist}}"),
            cover_field: Some("cover_id"),
            badge: Some("{{item.rating}}★"),
            progress: Some("item.progress"),
            columns: Some(3),
            tone: Some(Tone::Accent),
        },
        &base_ctx(),
        Some("indigo"),
        |_, _| None,
    );
    assert!(!shelf.is_empty);
    assert_eq!(shelf.items.len(), 2);
    assert_eq!(shelf.items[0].cover_attachment_id, Some(valid_sha));
    assert_eq!(shelf.items[0].progress, Some(1.0));
    assert_eq!(shelf.items[1].cover_attachment_id, None);
    assert_eq!(shelf.items[1].progress, None);

    let s1 = build_cover_seed("Kind of Blue", Some("Miles Davis"), Some("indigo"));
    let s2 = build_cover_seed("Kind of Blue", Some("Miles Davis"), Some("indigo"));
    assert_eq!(deterministic_cover_hash(&s1), deterministic_cover_hash(&s2));
}

#[test]
fn kanban_board_preserves_schema_enum_order_including_empty_lanes() {
    let ir = vinyl_ir();
    let mut r1 = BTreeMap::new();
    r1.insert("id".to_string(), HolmValue::Text("a1".to_string()));
    r1.insert(
        "title".to_string(),
        HolmValue::Text("Blue Train".to_string()),
    );
    r1.insert(
        "artist".to_string(),
        HolmValue::Text("John Coltrane".to_string()),
    );
    r1.insert("status".to_string(), HolmValue::Text("已收".to_string()));
    r1.insert("rating".to_string(), HolmValue::Float(5.0));

    let mut r2 = BTreeMap::new();
    r2.insert("id".to_string(), HolmValue::Text("a2".to_string()));
    r2.insert(
        "title".to_string(),
        HolmValue::Text("Mystery Vinyl".to_string()),
    );
    r2.insert("status".to_string(), HolmValue::Text("待分类".to_string()));

    let board = evaluate_kanban_board(
        &KanbanBoardEvalInput {
            ir: &ir,
            query_id: Some("all_albums"),
            rows: &[r1, r2],
            group_field: "status",
            title: "{{item.title}}",
            subtitle: Some("{{item.artist}}"),
            trailing: Some("{{item.rating}}★"),
            tone: Some(Tone::Accent),
            on_move: ResolvedActionBinding {
                action: "move_album_status".to_string(),
                params: BTreeMap::new(),
                confirm: None,
            },
        },
        &base_ctx(),
        |_, _| None,
    );

    let keys: Vec<&str> = board.columns.iter().map(|c| c.key.as_str()).collect();
    assert_eq!(keys, vec!["想收", "在听", "已收", "待分类"]);
    assert_eq!(board.columns[0].count, 0);
    assert_eq!(board.columns[1].count, 0);
    assert_eq!(board.columns[2].count, 1);
    assert_eq!(board.columns[3].count, 1);

    let move_params = build_kanban_move_params(&BTreeMap::new(), "a1", "在听");
    assert_eq!(
        move_params.get("record_id"),
        Some(&HolmValue::Text("a1".to_string()))
    );
    assert_eq!(
        move_params.get("target_group"),
        Some(&HolmValue::Text("在听".to_string()))
    );
}

#[test]
fn quadrant_board_normalizes_auto_and_fixed_ranges_and_guards_extremes() {
    assert!((normalize_axis_value(50.0, 0.0, 100.0) - 0.5).abs() < 1e-9);
    assert!((normalize_axis_value(42.0, 42.0, 42.0) - 0.5).abs() < 1e-9);
    assert!((normalize_axis_value(f64::NAN, 0.0, 100.0) - 0.5).abs() < 1e-9);
    assert!((normalize_axis_value(999.0, 0.0, 100.0) - 1.0).abs() < 1e-9);
    assert!((normalize_axis_value(-50.0, 0.0, 100.0) - 0.0).abs() < 1e-9);

    let mut r1 = BTreeMap::new();
    r1.insert("id".to_string(), HolmValue::Text("p1".to_string()));
    r1.insert("name".to_string(), HolmValue::Text("Morning".to_string()));
    r1.insert("energy".to_string(), HolmValue::Float(80.0));
    r1.insert("mood".to_string(), HolmValue::Float(90.0));

    let mut r2 = BTreeMap::new();
    r2.insert("id".to_string(), HolmValue::Text("p2".to_string()));
    r2.insert("name".to_string(), HolmValue::Text("Bad".to_string()));
    r2.insert("energy".to_string(), HolmValue::Float(f64::INFINITY));
    r2.insert("mood".to_string(), HolmValue::Float(50.0));

    let mut r3 = BTreeMap::new();
    r3.insert("id".to_string(), HolmValue::Text("p3".to_string()));
    r3.insert("name".to_string(), HolmValue::Text("Evening".to_string()));
    r3.insert("energy".to_string(), HolmValue::Float(80.0));
    r3.insert("mood".to_string(), HolmValue::Float(90.0));

    let board = evaluate_quadrant_board(
        &QuadrantBoardEvalInput {
            rows: &[r1, r2, r3],
            x_field: "energy",
            y_field: "mood",
            label: "{{item.name}}",
            x_min: None,
            x_max: None,
            y_min: None,
            y_max: None,
            quadrant_labels: None,
            tone: Some(Tone::Accent),
        },
        &base_ctx(),
        |_, _| None,
    );
    // Infinite point dropped cleanly; equal auto-range centers at 0.5
    assert_eq!(board.points.len(), 2);
    assert!((board.points[0].x_norm - 0.5).abs() < 1e-9);
    assert!((board.points[0].y_norm - 0.5).abs() < 1e-9);
    assert_eq!(DEFAULT_QUADRANT_LABELS_EN.len(), 4);
    assert_eq!(
        board.quadrant_labels,
        DEFAULT_QUADRANT_LABELS_ZH
            .iter()
            .map(|s| (*s).to_string())
            .collect::<Vec<_>>()
    );
}
