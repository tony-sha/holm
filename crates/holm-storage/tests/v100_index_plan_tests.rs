use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use holm_storage::{HolmStorage, IndexSlotBinding, NewAgentRoutineRun, UpsertAgentRoutine};
use rusqlite::{params, Connection, OpenFlags};
use serde_json::{json, Value};

const NOW_MS: i64 = 1_797_480_000_000;
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDbPath(PathBuf);

impl TempDbPath {
    fn new(label: &str) -> Self {
        let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("holm_v100_idx_{label}_{pid}_{id}.sqlite"));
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

fn explain_plan(conn: &Connection, sql: &str, params: &[&dyn rusqlite::ToSql]) -> Vec<String> {
    let mut stmt = conn
        .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
        .unwrap_or_else(|e| panic!("prepare EXPLAIN failed for `{sql}`: {e}"));
    stmt.query_map(params, |row| row.get::<_, String>(3))
        .expect("query_map")
        .collect::<std::result::Result<Vec<_>, _>>()
        .expect("collect plan details")
}

fn assert_uses_index(
    conn: &Connection,
    label: &str,
    sql: &str,
    params: &[&dyn rusqlite::ToSql],
    expected_index: &str,
    table_name: &str,
) {
    let plan = explain_plan(conn, sql, params);
    let joined = plan.join(" | ");
    let bare_scan = format!("SCAN {table_name}");
    assert!(
        joined.contains(expected_index),
        "[{label}] expected index `{expected_index}` in plan: {joined}"
    );
    assert!(
        !plan.iter().any(|line| {
            let trimmed = line.trim();
            trimmed == bare_scan
                || trimmed.starts_with(&format!("{bare_scan} "))
                    && !trimmed.contains("USING INDEX")
                    && !trimmed.contains("USING COVERING INDEX")
        }),
        "[{label}] unexpected full table scan on `{table_name}`: {joined}"
    );
}

#[test]
fn v100_core_queries_use_expected_sqlite_indexes() {
    let tmp = TempDbPath::new("plan");
    let storage = HolmStorage::open(tmp.path()).expect("open file WAL storage");

    let ir_json = json!({
        "ir_version": "1.0",
        "meta": {
            "island_id": "life_lab",
            "name": "Life Lab",
            "icon": "sparkles",
            "accent": "teal"
        },
        "schema": {
            "entities": {
                "entry": {
                    "fields": {
                        "logged_at": { "field_type": "timestamp", "required": true, "index_slot": "ts_1" },
                        "score": { "field_type": "number", "required": true, "index_slot": "num_1" },
                        "label": { "field_type": "text", "required": true, "index_slot": "text_1" }
                    }
                }
            }
        },
        "views": {
            "home": { "id": "h", "type": "page", "title": "Home", "children": [] }
        }
    })
    .to_string();

    storage
        .create_island("life_lab", "Life Lab", &ir_json, "init", NOW_MS)
        .expect("create island");

    let binding = IndexSlotBinding {
        text_1: Some("label".to_string()),
        num_1: Some("score".to_string()),
        ts_1: Some("logged_at".to_string()),
    };
    let mut batch = Vec::with_capacity(200);
    for i in 0..200 {
        let mut map = BTreeMap::new();
        map.insert("logged_at".to_string(), Value::from(NOW_MS - i * 3_600_000));
        map.insert("score".to_string(), Value::from(i as f64));
        map.insert(
            "label".to_string(),
            Value::from(format!("tag_{:02}", i % 20)),
        );
        batch.push(map);
    }
    storage
        .insert_records_batch("life_lab", "entry", 1, batch, &binding, NOW_MS)
        .expect("seed records");

    // Seed v7/v8 local-only tables.
    storage
        .create_agent_session(Some("life_lab"), "Session A", NOW_MS)
        .expect("create session");
    storage
        .upsert_agent_routine(&UpsertAgentRoutine {
            routine_id: "r_life_lab",
            island_id: Some("life_lab"),
            title: "Day 14 Review",
            prompt_text: "Summarize experiment",
            trigger_kind: "schedule",
            trigger_json: r#"{"hour":9,"minute":0}"#,
            cooldown_bucket: "day",
            enabled: true,
            now_ms: NOW_MS,
        })
        .expect("upsert routine");
    storage
        .insert_agent_routine_run(&NewAgentRoutineRun {
            run_id: "run_1",
            routine_id: "r_life_lab",
            island_id: Some("life_lab"),
            dedup_key: "r_life_lab:2026-12-22",
            status: "unread",
            title: "Review ready",
            summary_markdown: "All good.",
            widget_json: None,
            engine_mode: "offline_template",
            created_at: NOW_MS,
        })
        .expect("insert routine run");
    storage
        .upsert_today_space_pin("life_lab", 0, "1", true, NOW_MS)
        .expect("upsert pin");

    drop(storage);

    // Open independently in strict read-only mode (no production code changes needed).
    let conn = Connection::open_with_flags(tmp.path(), OpenFlags::SQLITE_OPEN_READ_ONLY)
        .expect("open read-only sqlite");
    conn.execute_batch("PRAGMA query_only = ON;")
        .expect("set query_only");

    let min_ts = NOW_MS - 10 * 86_400_000;
    let max_ts = NOW_MS;
    assert_uses_index(
        &conn,
        "records_ts_1_range",
        "SELECT record_id, payload_json FROM records \
         WHERE island_id = ?1 AND entity = ?2 AND deleted_at IS NULL \
           AND idx_ts_1 >= ?3 AND idx_ts_1 <= ?4 \
         ORDER BY idx_ts_1 DESC LIMIT 100",
        params!["life_lab", "entry", min_ts, max_ts],
        "idx_records_ts_1",
        "records",
    );

    assert_uses_index(
        &conn,
        "records_num_1_range",
        "SELECT record_id FROM records \
         WHERE island_id = ?1 AND entity = ?2 AND deleted_at IS NULL \
           AND idx_num_1 >= ?3 AND idx_num_1 <= ?4",
        params!["life_lab", "entry", 10.0_f64, 50.0_f64],
        "idx_records_num_1",
        "records",
    );

    assert_uses_index(
        &conn,
        "records_text_1_eq",
        "SELECT record_id FROM records \
         WHERE island_id = ?1 AND entity = ?2 AND deleted_at IS NULL \
           AND idx_text_1 = ?3",
        params!["life_lab", "entry", "tag_05"],
        "idx_records_text_1",
        "records",
    );

    assert_uses_index(
        &conn,
        "agent_sessions_active",
        "SELECT session_id, title FROM agent_sessions \
         WHERE island_id = ?1 AND is_active = 1 \
         ORDER BY updated_at DESC, session_id DESC LIMIT 1",
        params!["life_lab"],
        "idx_agent_sessions_island_active",
        "agent_sessions",
    );

    assert_uses_index(
        &conn,
        "agent_routines_island_enabled",
        "SELECT routine_id, title FROM agent_routines \
         WHERE island_id = ?1 AND enabled = 1",
        params!["life_lab"],
        "idx_agent_routines_island_enabled",
        "agent_routines",
    );

    assert_uses_index(
        &conn,
        "agent_routine_runs_status_time",
        "SELECT run_id, title FROM agent_routine_runs \
         WHERE status = ?1 ORDER BY created_at DESC LIMIT 20",
        params!["unread"],
        "idx_agent_routine_runs_status_time",
        "agent_routine_runs",
    );

    // Note: today_space_pins may be tiny (6 rows); verify the planner recognizes the ordering index.
    let pins_plan = explain_plan(
        &conn,
        "SELECT island_id, sort_order, tile_span, show_live_vector, pinned_at \
         FROM today_space_pins \
         ORDER BY sort_order ASC, pinned_at ASC",
        &[],
    );
    let pins_joined = pins_plan.join(" | ");
    assert!(
        pins_joined.contains("idx_today_space_pins_order"),
        "[today_space_pins_order] expected idx_today_space_pins_order in plan: {pins_joined}"
    );
}
