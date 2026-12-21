//! Cross-island recent activity summary for HolmAgentCore (`get_recent_activity`).
//!
//! Purely synchronous, zero-network, read-only SQLite aggregation.
//! Strips sync metadata (`hlc_ts`, `field_hlcs`, `device_id`, `sync_*`) and 64-hex attachment IDs.

use std::collections::BTreeMap;

use holm_ir::IslandIr;
use holm_storage::{HolmStorage, RecordFilter};
use serde::{Deserialize, Serialize};

const MS_PER_DAY: i64 = 86_400_000;
pub const DEFAULT_ACTIVITY_DAYS: u32 = 7;
pub const MAX_ACTIVITY_DAYS: u32 = 30;
pub const DEFAULT_ACTIVITY_LIMIT: u32 = 30;
pub const MAX_ACTIVITY_LIMIT: u32 = 50;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentActivityItem {
    pub kind: String, // "record" | "revision" | "todo" | "memory"
    pub island_id: Option<String>,
    pub island_name: Option<String>,
    pub title: String,
    pub subtitle: Option<String>,
    pub entity: Option<String>,
    pub target_id: String,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentActivityReport {
    pub days: u32,
    pub limit: u32,
    pub total_matched: usize,
    pub by_island_counts: BTreeMap<String, u64>,
    pub items: Vec<AgentActivityItem>,
}

/// Replaces standalone 64-hex attachment digests with a friendly placeholder.
#[must_use]
pub fn redact_attachment_ids(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_ascii_hexdigit() {
            cur.push(ch);
        } else {
            if cur.len() == 64 {
                out.push_str("[图片附件]");
            } else {
                out.push_str(&cur);
            }
            cur.clear();
            out.push(ch);
        }
    }
    if cur.len() == 64 {
        out.push_str("[图片附件]");
    } else {
        out.push_str(&cur);
    }
    out
}

fn summarize_record_fields(payload: &BTreeMap<String, serde_json::Value>) -> String {
    let mut parts = Vec::new();
    for (k, v) in payload {
        if k.starts_with("sync_") || k == "hlc_ts" || k == "field_hlcs_json" || k == "deleted_hlc" {
            continue;
        }
        let val_str = match v {
            serde_json::Value::String(s) => {
                if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
                    "[图片附件]".to_string()
                } else if s.chars().count() > 28 {
                    let truncated: String = s.chars().take(28).collect();
                    format!("{truncated}…")
                } else {
                    redact_attachment_ids(s)
                }
            }
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::Bool(b) => if *b { "是" } else { "否" }.to_string(),
            serde_json::Value::Null => continue,
            _ => continue,
        };
        parts.push(format!("{k}: {val_str}"));
        if parts.len() >= 3 {
            break;
        }
    }
    if parts.is_empty() {
        "记录更新".to_string()
    } else {
        parts.join(" · ")
    }
}

/// Summarizes recent activity across islands, revisions, local todos, and memories.
pub fn collect_recent_activity(
    storage: &HolmStorage,
    days: Option<u32>,
    limit: Option<u32>,
    island_id_filter: Option<&str>,
    now_ms: i64,
) -> Result<AgentActivityReport, crate::RuntimeError> {
    let capped_days = days
        .unwrap_or(DEFAULT_ACTIVITY_DAYS)
        .clamp(1, MAX_ACTIVITY_DAYS);
    let capped_limit = limit
        .unwrap_or(DEFAULT_ACTIVITY_LIMIT)
        .clamp(1, MAX_ACTIVITY_LIMIT);
    let cutoff_ms = now_ms.saturating_sub(i64::from(capped_days).saturating_mul(MS_PER_DAY));

    let islands = storage.list_islands()?;
    let mut items = Vec::new();
    let mut by_island_counts: BTreeMap<String, u64> = BTreeMap::new();

    for island in &islands {
        if let Some(filter_id) = island_id_filter {
            if island.island_id != filter_id {
                continue;
            }
        }
        let head = storage.get_head_revision(&island.island_id)?;
        let ir_opt = serde_json::from_str::<IslandIr>(&head.ir_json).ok();
        let island_name = ir_opt
            .as_ref()
            .map(|ir| ir.meta.name.clone())
            .unwrap_or_else(|| island.name.clone());

        if let Some(ir) = ir_opt {
            for entity_name in ir.schema.entities.keys() {
                let recs = storage.list_records(
                    &island.island_id,
                    entity_name,
                    Some(&RecordFilter {
                        include_deleted: false,
                        limit: Some(capped_limit as usize),
                        ..Default::default()
                    }),
                )?;
                for rec in recs {
                    let ts = rec.updated_at.max(rec.created_at);
                    if ts < cutoff_ms {
                        continue;
                    }
                    *by_island_counts
                        .entry(island.island_id.clone())
                        .or_insert(0) += 1;
                    items.push(AgentActivityItem {
                        kind: "record".to_string(),
                        island_id: Some(island.island_id.clone()),
                        island_name: Some(island_name.clone()),
                        title: summarize_record_fields(&rec.payload),
                        subtitle: Some(entity_name.clone()),
                        entity: Some(entity_name.clone()),
                        target_id: rec.record_id,
                        timestamp_ms: ts,
                    });
                }
            }
        }

        let revs = storage.list_revisions(&island.island_id)?;
        for rev in revs.into_iter().take(10) {
            if rev.created_at < cutoff_ms {
                continue;
            }
            *by_island_counts
                .entry(island.island_id.clone())
                .or_insert(0) += 1;
            items.push(AgentActivityItem {
                kind: "revision".to_string(),
                island_id: Some(island.island_id.clone()),
                island_name: Some(island_name.clone()),
                title: rev.summary,
                subtitle: Some(format!("v{}", rev.schema_rev)),
                entity: None,
                target_id: rev.rev_id,
                timestamp_ms: rev.created_at,
            });
        }
    }

    let todos = storage.list_agent_todos(Some("all"), island_id_filter, capped_limit)?;
    for todo in todos {
        if todo.updated_at < cutoff_ms {
            continue;
        }
        items.push(AgentActivityItem {
            kind: "todo".to_string(),
            island_id: todo.island_id,
            island_name: None,
            title: todo.title,
            subtitle: Some(todo.status),
            entity: None,
            target_id: todo.todo_id,
            timestamp_ms: todo.updated_at,
        });
    }

    if island_id_filter.is_none() {
        let memories = storage.list_shaper_memories(false)?;
        for mem in memories {
            if mem.updated_at < cutoff_ms {
                continue;
            }
            items.push(AgentActivityItem {
                kind: "memory".to_string(),
                island_id: None,
                island_name: None,
                title: mem.content,
                subtitle: Some(mem.category.as_str().to_string()),
                entity: None,
                target_id: mem.memory_id,
                timestamp_ms: mem.updated_at,
            });
        }
    }

    items.sort_by(|a, b| {
        b.timestamp_ms
            .cmp(&a.timestamp_ms)
            .then_with(|| a.target_id.cmp(&b.target_id))
    });
    let total_matched = items.len();
    items.truncate(capped_limit as usize);

    Ok(AgentActivityReport {
        days: capped_days,
        limit: capped_limit,
        total_matched,
        by_island_counts,
        items,
    })
}
