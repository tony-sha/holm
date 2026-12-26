//! Flat UniFFI 0.29 backing implementations for Holm v0.5.0 Talk-to-Your-Island (`WS-A`).
//!
//! Integrator wires the two existing Phase-0 stub methods in `crates/holm-ffi/src/lib.rs`
//! to delegate to [`classify_talk_intent_impl`] and [`answer_local_data_question_impl`],
//! keeping UniFFI checksums unchanged.

use holm_ir::IslandIr;
use holm_runtime::qa_engine::{
    answer_local_data_question as rt_answer_local_data_question, build_sanitized_polish_payload,
    LocalQaAnswer, QaBreakdownItem,
};
use holm_runtime::talk_intent::{
    classify_talk_intent as rt_classify_talk_intent, IntentConfidence, TalkIntentResult, TalkMode,
};

use crate::types::{
    FfiIntentConfidence, FfiLocalQaAnswer, FfiQaBreakdownItem, FfiTalkIntentResult, FfiTalkMode,
};
use crate::{HolmEngine, HolmFfiError};

impl From<FfiTalkMode> for TalkMode {
    fn from(v: FfiTalkMode) -> Self {
        match v {
            FfiTalkMode::Log => Self::Log,
            FfiTalkMode::Ask => Self::Ask,
            FfiTalkMode::Shape => Self::Shape,
        }
    }
}

impl From<TalkMode> for FfiTalkMode {
    fn from(v: TalkMode) -> Self {
        match v {
            TalkMode::Log => Self::Log,
            TalkMode::Ask => Self::Ask,
            TalkMode::Shape => Self::Shape,
        }
    }
}

impl From<IntentConfidence> for FfiIntentConfidence {
    fn from(v: IntentConfidence) -> Self {
        match v {
            IntentConfidence::High => Self::High,
            IntentConfidence::Ambiguous => Self::Ambiguous,
        }
    }
}

impl From<TalkIntentResult> for FfiTalkIntentResult {
    fn from(v: TalkIntentResult) -> Self {
        Self {
            mode: v.mode.into(),
            confidence: v.confidence.into(),
            score: v.score,
            reason_zh: v.reason_zh,
            reason_en: v.reason_en,
            locked: v.locked,
        }
    }
}

impl From<QaBreakdownItem> for FfiQaBreakdownItem {
    fn from(v: QaBreakdownItem) -> Self {
        Self {
            label: v.label,
            value: v.value,
            count: v.count,
        }
    }
}

impl From<LocalQaAnswer> for FfiLocalQaAnswer {
    fn from(v: LocalQaAnswer) -> Self {
        Self {
            headline_zh: v.headline_zh,
            headline_en: v.headline_en,
            primary_value: v.primary_value,
            unit: v.unit,
            matched_count: v.matched_count,
            time_window_label: v.time_window_label,
            breakdown: v.breakdown.into_iter().map(Into::into).collect(),
            source_query_summary: v.source_query_summary,
        }
    }
}

/// Offline sub-millisecond intent classification entry point backing `HolmEngine::classify_talk_intent`.
pub fn classify_talk_intent_impl(
    _engine: &HolmEngine,
    _island_id: String,
    raw_input: String,
    locked_mode: Option<FfiTalkMode>,
) -> Result<FfiTalkIntentResult, HolmFfiError> {
    let result = rt_classify_talk_intent(&raw_input, locked_mode.map(Into::into));
    Ok(result.into())
}

/// Pure-local read-only SQLite QA entry point backing `HolmEngine::answer_local_data_question`.
pub fn answer_local_data_question_impl(
    engine: &HolmEngine,
    island_id: String,
    raw_question: String,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<FfiLocalQaAnswer, HolmFfiError> {
    let storage = engine.lock_storage()?;
    let head = storage.get_head_revision(&island_id)?;
    let ir: IslandIr = serde_json::from_str(&head.ir_json).map_err(|e| HolmFfiError::Runtime {
        message: format!("invalid head IR JSON: {e}"),
    })?;
    let answer = rt_answer_local_data_question(
        &ir,
        &storage,
        &island_id,
        &raw_question,
        now_ms,
        tz_offset_secs,
    )?;
    Ok(answer.into())
}

/// Serializes a strictly sanitized aggregate payload JSON safe for optional user-triggered
/// answer polishing (strips raw notes, record bodies, `_id`, and 64-hex attachment IDs).
#[must_use]
pub fn build_sanitized_polish_payload_json(answer: &FfiLocalQaAnswer, locale: &str) -> String {
    let rt_answer = LocalQaAnswer {
        headline_zh: answer.headline_zh.clone(),
        headline_en: answer.headline_en.clone(),
        primary_value: answer.primary_value,
        unit: answer.unit.clone(),
        matched_count: answer.matched_count,
        time_window_label: answer.time_window_label.clone(),
        breakdown: answer
            .breakdown
            .iter()
            .map(|b| QaBreakdownItem {
                label: b.label.clone(),
                value: b.value,
                count: b.count,
            })
            .collect(),
        source_query_summary: answer.source_query_summary.clone(),
    };
    let payload = build_sanitized_polish_payload(&rt_answer, locale);
    serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_ir::{FieldSpec, FieldType, IslandMeta, SchemaSpec, ViewNode, ViewNodeKind};
    use std::collections::BTreeMap;

    const NOW_MS: i64 = 1_797_825_600_000;
    const TZ_UTC8: i32 = 8 * 3600;

    fn test_ledger_ir_json() -> String {
        let mut fields = BTreeMap::new();
        fields.insert(
            "title".to_string(),
            FieldSpec {
                field_type: FieldType::Text,
                required: true,
                default: None,
                min: None,
                max: None,
                enum_values: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        fields.insert(
            "amount".to_string(),
            FieldSpec {
                field_type: FieldType::Number,
                required: true,
                default: None,
                min: Some(0.0),
                max: None,
                enum_values: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        fields.insert(
            "category".to_string(),
            FieldSpec {
                field_type: FieldType::Enum,
                required: true,
                default: None,
                min: None,
                max: None,
                enum_values: Some(vec!["餐饮".to_string(), "交通".to_string()]),
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        fields.insert(
            "note".to_string(),
            FieldSpec {
                field_type: FieldType::Text,
                required: false,
                default: None,
                min: None,
                max: None,
                enum_values: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        fields.insert(
            "spent_at".to_string(),
            FieldSpec {
                field_type: FieldType::Timestamp,
                required: true,
                default: None,
                min: None,
                max: None,
                enum_values: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        let mut entities = BTreeMap::new();
        entities.insert(
            "expense".to_string(),
            holm_ir::EntitySpec {
                label: Some("消费记录".to_string()),
                fields,
            },
        );
        let mut views = BTreeMap::new();
        views.insert(
            "home".to_string(),
            ViewNode {
                id: "home".to_string(),
                column: None,
                kind: ViewNodeKind::Page {
                    title: "记账".to_string(),
                    subtitle: None,
                    desktop_layout: None,
                    toolbar: Vec::new(),
                    children: Vec::new(),
                    archetype: None,
                    layout_explicit: false,
                },
                cross_filter: None,
                node_style: None,
                tone_expr: None,
            },
        );
        let ir = IslandIr {
            ir_version: holm_ir::IR_VERSION_V0_5.to_string(),
            meta: IslandMeta {
                island_id: "talk_ffi_test".to_string(),
                name: "记账测试岛".to_string(),
                description: None,
                icon: "creditcard.fill".to_string(),
                accent: "amber".to_string(),
                capabilities: vec!["local_storage".to_string()],
                cover_attachment_id: None,
            },
            schema: SchemaSpec { entities },
            state: BTreeMap::new(),
            queries: BTreeMap::new(),
            views,
            actions: BTreeMap::new(),
            integrations: None,
            theme: None,
            reminders: Vec::new(),
        };
        serde_json::to_string(&ir).unwrap()
    }

    #[test]
    fn talk_ffi_roundtrip_and_zero_write_guarantee() {
        let engine = HolmEngine::open_in_memory().unwrap();
        let island_id = engine.install_seed_if_empty(test_ledger_ir_json()).unwrap();

        let log_res =
            classify_talk_intent_impl(&engine, island_id.clone(), "午饭牛肉面 38".into(), None)
                .unwrap();
        assert_eq!(log_res.mode, FfiTalkMode::Log);
        assert_eq!(log_res.confidence, FfiIntentConfidence::High);

        let ask_res = classify_talk_intent_impl(
            &engine,
            island_id.clone(),
            "这个月餐饮花了多少？".into(),
            None,
        )
        .unwrap();
        assert_eq!(ask_res.mode, FfiTalkMode::Ask);

        let locked_res = classify_talk_intent_impl(
            &engine,
            island_id.clone(),
            "咖啡 28".into(),
            Some(FfiTalkMode::Ask),
        )
        .unwrap();
        assert_eq!(locked_res.mode, FfiTalkMode::Ask);
        assert!(locked_res.locked);

        let shape_res = classify_talk_intent_impl(
            &engine,
            island_id.clone(),
            "加一个饼图并换成复古掌机主题".into(),
            None,
        )
        .unwrap();
        assert_eq!(shape_res.mode, FfiTalkMode::Shape);

        let amb_res =
            classify_talk_intent_impl(&engine, island_id.clone(), "咖啡 30?".into(), None).unwrap();
        assert_eq!(amb_res.confidence, FfiIntentConfidence::Ambiguous);

        // Insert one record with sensitive note and verify QA never writes records/oplog.
        let secret_note = "PRIVATE_MEETING_NOTE_DO_NOT_LEAK";
        let att_id = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let rec_id = {
            let storage = engine.lock_storage().unwrap();
            let mut payload = BTreeMap::new();
            payload.insert("title".into(), serde_json::json!("午饭牛肉面"));
            payload.insert("amount".into(), serde_json::json!(38.0));
            payload.insert("category".into(), serde_json::json!("餐饮"));
            payload.insert(
                "note".into(),
                serde_json::json!(format!("{secret_note} {att_id}")),
            );
            payload.insert("spent_at".into(), serde_json::json!(NOW_MS - 1_000));
            storage
                .insert_record(
                    &island_id,
                    "expense",
                    1,
                    payload,
                    &holm_storage::IndexSlotBinding::default(),
                    NOW_MS,
                )
                .unwrap()
                .record_id
        };

        let oplog_before = {
            let storage = engine.lock_storage().unwrap();
            storage.list_oplog(&island_id, false).unwrap().len()
        };
        let records_before = {
            let storage = engine.lock_storage().unwrap();
            storage
                .list_records(&island_id, "expense", None)
                .unwrap()
                .len()
        };

        let answer = answer_local_data_question_impl(
            &engine,
            island_id.clone(),
            "这个月餐饮花了多少？".into(),
            NOW_MS,
            TZ_UTC8,
        )
        .unwrap();
        assert_eq!(answer.matched_count, 1);
        assert_eq!(answer.primary_value, Some(38.0));

        let oplog_after = {
            let storage = engine.lock_storage().unwrap();
            storage.list_oplog(&island_id, false).unwrap().len()
        };
        let records_after = {
            let storage = engine.lock_storage().unwrap();
            storage
                .list_records(&island_id, "expense", None)
                .unwrap()
                .len()
        };
        assert_eq!(oplog_before, oplog_after);
        assert_eq!(records_before, records_after);

        let polish_json = build_sanitized_polish_payload_json(&answer, "zh-Hans");
        assert!(!polish_json.contains(secret_note));
        assert!(!polish_json.contains(att_id));
        assert!(!polish_json.contains(&rec_id));
        assert!(polish_json.contains("38"));
    }
}
