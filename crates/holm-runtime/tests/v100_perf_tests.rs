use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use holm_ir::IslandIr;
use holm_runtime::{build_resolved_arena_with_queries, evaluate_queries, EvalClock};
use holm_storage::{HolmStorage, IndexSlotBinding};
use serde_json::{json, Value};

const NOW_MS: i64 = 1_797_480_000_000;
const TZ_OFFSET_SECS: i32 = 8 * 3600;
const WARMUP_ITERS: usize = 3;
const MEASURE_ITERS: usize = 20;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDbPath(PathBuf);

impl TempDbPath {
    fn new(label: &str) -> Self {
        let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("holm_v100_perf_{label}_{pid}_{id}.sqlite"));
        let _ = std::fs::remove_file(&path);
        Self(path)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempDbPath {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let mut wal = self.0.as_os_str().to_os_string();
        wal.push("-wal");
        let _ = std::fs::remove_file(wal);
        let mut shm = self.0.as_os_str().to_os_string();
        shm.push("-shm");
        let _ = std::fs::remove_file(shm);
    }
}

fn percentile_ms(samples: &mut [Duration], num: usize, den: usize) -> f64 {
    samples.sort();
    let idx = (samples.len().saturating_sub(1) * num) / den;
    samples[idx].as_secs_f64() * 1_000.0
}

fn build_flagship_experiment_ir(island_id: &str, title: &str, theme_style: &str) -> IslandIr {
    let spec = json!({
        "ir_version": "1.0",
        "meta": {
            "island_id": island_id,
            "name": title,
            "icon": "chart.line.uptrend.xyaxis",
            "accent": "teal",
            "capabilities": []
        },
        "schema": {
            "entities": {
                "experiment_log": {
                    "label": "Experiment Log",
                    "fields": {
                        "day_num": { "field_type": "number", "required": true },
                        "logged_at": { "field_type": "timestamp", "required": true, "index_slot": "ts_1" },
                        "metric_val": { "field_type": "number", "required": true, "index_slot": "num_1" },
                        "adhered": { "field_type": "bool", "required": false, "default": true },
                        "feeling": {
                            "field_type": "enum",
                            "required": false,
                            "enum_values": ["steady", "energized", "tired"]
                        },
                        "note": { "field_type": "text", "required": false, "index_slot": "text_1" }
                    }
                }
            }
        },
        "state": {},
        "queries": {
            "recent_logs": {
                "entity": "experiment_log",
                "order_by": { "expr": "logged_at", "direction": "desc" },
                "limit": 200
            },
            "summary": {
                "entity": "experiment_log",
                "aggregate": {
                    "total_count": "count()",
                    "avg_metric": "avg(metric_val)"
                }
            },
            "all_window": {
                "entity": "experiment_log",
                "order_by": { "expr": "logged_at", "direction": "desc" },
                "limit": 1000
            }
        },
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": title,
                "archetype": "journey_path",
                "children": [
                    {
                        "id": "metrics",
                        "type": "metric_grid",
                        "columns": 2,
                        "children": [
                            {
                                "id": "m_count",
                                "type": "metric_card",
                                "label": "Logs",
                                "value": "{{queries.summary.total_count}}",
                                "variant": "hero"
                            },
                            {
                                "id": "m_avg",
                                "type": "metric_card",
                                "label": "Average",
                                "value": "{{queries.summary.avg_metric}}"
                            }
                        ]
                    },
                    {
                        "id": "trend_plot",
                        "type": "visual_plot",
                        "mark": "band",
                        "data": "queries.recent_logs",
                        "x": "logged_at",
                        "y": "metric_val",
                        "reference_lines": [
                            { "value": 6.5, "label": "Goal", "tone": "positive", "dashed": true }
                        ],
                        "title": "Experiment Curve"
                    },
                    {
                        "id": "heatmap",
                        "type": "heatmap_grid",
                        "data": "queries.recent_logs",
                        "date_field": "logged_at",
                        "value_field": "metric_val",
                        "days": 30,
                        "title": "Consistency"
                    },
                    {
                        "id": "log_list",
                        "type": "list",
                        "data": "queries.recent_logs",
                        "item_template": {
                            "id": "row_tpl",
                            "type": "record_row",
                            "title": "{{note}}",
                            "subtitle": "{{feeling}}",
                            "trailing": "{{metric_val}}"
                        },
                        "empty_state": {
                            "id": "empty_tpl",
                            "type": "empty_state",
                            "title": "No entries"
                        }
                    }
                ]
            }
        },
        "actions": {},
        "theme": { "style": theme_style }
    });
    serde_json::from_value(spec).expect("valid perf test IR")
}

fn seed_records(storage: &HolmStorage, island_id: &str, count: usize) {
    let binding = IndexSlotBinding {
        text_1: Some("note".to_string()),
        num_1: Some("metric_val".to_string()),
        ts_1: Some("logged_at".to_string()),
    };
    let feelings = ["steady", "energized", "tired"];
    let mut rows = Vec::with_capacity(count);
    for i in 0..count {
        let mut map = BTreeMap::new();
        map.insert("day_num".to_string(), Value::from((i % 14 + 1) as i64));
        map.insert(
            "logged_at".to_string(),
            Value::from(NOW_MS - (i as i64) * 3_600_000),
        );
        map.insert(
            "metric_val".to_string(),
            Value::from(5.0 + ((i % 35) as f64) * 0.1),
        );
        map.insert("adhered".to_string(), Value::from(i % 7 != 0));
        map.insert(
            "feeling".to_string(),
            Value::from(feelings[i % feelings.len()]),
        );
        map.insert(
            "note".to_string(),
            Value::from(format!("Synthetic log entry #{i}")),
        );
        rows.push(map);
    }
    storage
        .insert_records_batch(island_id, "experiment_log", 1, rows, &binding, NOW_MS)
        .expect("insert_records_batch");
}

#[test]
fn bench_a_1000_sqlite_records_query_and_arena_under_50ms() {
    let tmp = TempDbPath::new("1000_rows");
    let storage = HolmStorage::open(tmp.path()).expect("open file WAL SQLite");
    let ir = build_flagship_experiment_ir("life_lab", "Life Lab", "blueprint_arch");
    let ir_json = serde_json::to_string(&ir).expect("serialize IR");
    storage
        .create_island("life_lab", "Life Lab", &ir_json, "perf init", NOW_MS)
        .expect("create island");
    seed_records(&storage, "life_lab", 1_000);

    let clock = EvalClock::new(NOW_MS, TZ_OFFSET_SECS);
    let state = BTreeMap::new();
    let params = BTreeMap::new();
    let root_view = ir.views.get("home").expect("home view");

    // Warmup.
    for seq in 0..WARMUP_ITERS {
        let evaluated =
            evaluate_queries(&ir, &storage, "life_lab", &state, &params, clock).expect("eval");
        let arena = build_resolved_arena_with_queries(
            &ir, &storage, "life_lab", root_view, &evaluated, &state, &params, clock, seq as u64,
            None,
        )
        .expect("arena");
        assert!(!arena.nodes.is_empty());
        assert_eq!(
            evaluated.rows("all_window").expect("all_window").len(),
            1_000
        );
    }

    let mut samples = Vec::with_capacity(MEASURE_ITERS);
    for seq in 0..MEASURE_ITERS {
        let start = Instant::now();
        let evaluated =
            evaluate_queries(&ir, &storage, "life_lab", &state, &params, clock).expect("eval");
        let arena = build_resolved_arena_with_queries(
            &ir,
            &storage,
            "life_lab",
            root_view,
            &evaluated,
            &state,
            &params,
            clock,
            (WARMUP_ITERS + seq) as u64,
            None,
        )
        .expect("arena");
        let elapsed = start.elapsed();
        assert!(!arena.nodes.is_empty());
        samples.push(elapsed);
    }

    let p50 = percentile_ms(&mut samples, 1, 2);
    let p95 = percentile_ms(&mut samples, 95, 100);
    let mode = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    eprintln!(
        "[v100_perf bench_a 1000 records ({mode})] p50={p50:.2}ms p95={p95:.2}ms (target release < 50.00ms)"
    );

    if cfg!(not(debug_assertions)) {
        assert!(p50 < 50.0, "release p50 {p50:.2}ms exceeded 50ms budget");
        assert!(p95 < 50.0, "release p95 {p95:.2}ms exceeded 50ms budget");
    } else {
        assert!(
            p95 < 5_000.0,
            "debug p95 {p95:.2}ms unexpectedly slow (sanity bound 5000ms)"
        );
    }
}

#[test]
fn bench_b_today_space_6_island_aggregation_under_30ms() {
    let tmp = TempDbPath::new("6_islands");
    let storage = HolmStorage::open(tmp.path()).expect("open file WAL SQLite");

    let specs = [
        ("life_lab", "Life Lab", "blueprint_arch", 150_usize),
        ("weekend_handoff", "Weekend Handoff", "bento_glass", 120),
        (
            "decision_journal",
            "Decision Journal",
            "editorial_paper",
            100,
        ),
        ("object_afterlife", "Object Afterlife", "film_studio", 130),
        ("temp_rule_lab", "Temp Rule Lab", "swiss_brutal", 140),
        ("user_manual", "User Manual", "washi_journal", 110),
    ];

    let mut ir_map = BTreeMap::new();
    for (idx, (id, title, theme, count)) in specs.iter().enumerate() {
        let ir = build_flagship_experiment_ir(id, title, theme);
        let ir_json = serde_json::to_string(&ir).expect("serialize IR");
        storage
            .create_island(id, title, &ir_json, "perf init", NOW_MS)
            .expect("create island");
        seed_records(&storage, id, *count);
        storage
            .upsert_today_space_pin(id, idx as i64, "1", true, NOW_MS)
            .expect("pin island");
        ir_map.insert((*id).to_string(), ir);
    }

    let clock = EvalClock::new(NOW_MS, TZ_OFFSET_SECS);
    let state = BTreeMap::new();
    let params = BTreeMap::new();

    // Warmup.
    for seq in 0..WARMUP_ITERS {
        let pins = storage.list_today_space_pins().expect("list pins");
        assert_eq!(pins.len(), 6);
        for pin in &pins {
            let ir = ir_map.get(&pin.island_id).expect("ir");
            let root = ir.views.get("home").expect("home");
            let evaluated = evaluate_queries(ir, &storage, &pin.island_id, &state, &params, clock)
                .expect("eval");
            let arena = build_resolved_arena_with_queries(
                ir,
                &storage,
                &pin.island_id,
                root,
                &evaluated,
                &state,
                &params,
                clock,
                seq as u64,
                None,
            )
            .expect("arena");
            assert!(!arena.nodes.is_empty());
        }
    }

    let mut samples = Vec::with_capacity(MEASURE_ITERS);
    for seq in 0..MEASURE_ITERS {
        let start = Instant::now();
        let pins = storage.list_today_space_pins().expect("list pins");
        assert_eq!(pins.len(), 6);
        let mut total_nodes = 0usize;
        for pin in &pins {
            let ir = ir_map.get(&pin.island_id).expect("ir");
            let root = ir.views.get("home").expect("home");
            let evaluated = evaluate_queries(ir, &storage, &pin.island_id, &state, &params, clock)
                .expect("eval");
            let arena = build_resolved_arena_with_queries(
                ir,
                &storage,
                &pin.island_id,
                root,
                &evaluated,
                &state,
                &params,
                clock,
                (WARMUP_ITERS + seq) as u64,
                None,
            )
            .expect("arena");
            total_nodes += arena.nodes.len();
        }
        let elapsed = start.elapsed();
        assert!(total_nodes >= 6);
        samples.push(elapsed);
    }

    let p50 = percentile_ms(&mut samples, 1, 2);
    let p95 = percentile_ms(&mut samples, 95, 100);
    let mode = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    eprintln!(
        "[v100_perf bench_b 6 islands / 750 records ({mode})] p50={p50:.2}ms p95={p95:.2}ms (target release < 30.00ms)"
    );

    if cfg!(not(debug_assertions)) {
        assert!(p50 < 30.0, "release p50 {p50:.2}ms exceeded 30ms budget");
        assert!(p95 < 30.0, "release p95 {p95:.2}ms exceeded 30ms budget");
    } else {
        assert!(
            p95 < 5_000.0,
            "debug p95 {p95:.2}ms unexpectedly slow (sanity bound 5000ms)"
        );
    }
}
