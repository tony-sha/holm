//! Item118 N1 regression: unified agent record write normalization and
//! tolerant legacy-timestamp hydration.
//!
//! These tests lock the R3-94/N1 contract:
//! - timestamp text (RFC3339 with offset, offset-less date in the agent tz)
//!   converges to epoch millis on write;
//! - number/bool coercion (`"false"` -> false) and enum/min/max guards hold;
//! - unknown fields / missing required / explicit null are field-addressed
//!   errors and never produce a partial payload;
//! - update is explicit-fields-only and rejects null on required fields;
//! - the read path tolerates legacy offset-less/garbage timestamp text by
//!   degrading to default/Null instead of failing the whole record.

use std::collections::BTreeMap;

use chrono::TimeZone;
use holm_ir::{EntitySpec, FieldType, HolmValue};
use holm_runtime::value::{
    hydrate_record, normalize_record_payload, parse_timestamp_text_ms,
    LEGACY_TIMESTAMP_FALLBACK_OFFSET_SECS,
};
use holm_storage::StoredRecord;
use serde_json::{json, Value};

const TZ_PLUS8: i32 = 8 * 3600;

fn entity_spec() -> EntitySpec {
    serde_json::from_value(json!({
        "fields": {
            "title": {"field_type": "text", "required": true},
            "amount": {"field_type": "number", "required": true, "min": 0},
            "paid": {"field_type": "bool", "default": false},
            "kind": {"field_type": "enum", "enum_values": ["expense", "income"], "required": true},
            "spent_at": {"field_type": "timestamp"},
            "note": {"field_type": "text", "default": "未填写"}
        }
    }))
    .expect("entity spec deserializes")
}

fn raw(map: serde_json::Map<String, Value>) -> BTreeMap<String, Value> {
    map.into_iter().collect()
}

// ---------------------------------------------------------------------------
// parse_timestamp_text_ms
// ---------------------------------------------------------------------------

#[test]
fn explicit_offset_rfc3339_is_exact_instant() {
    // 2026-12-24 08:43:00 +08:00 == 2026-12-24 00:43:00 UTC.
    let ms = parse_timestamp_text_ms("2026-12-24T08:43:00+08:00", TZ_PLUS8)
        .expect("explicit offset parses");
    let expected = chrono::DateTime::parse_from_rfc3339("2026-12-24T00:43:00Z")
        .unwrap()
        .timestamp_millis();
    assert_eq!(ms, expected);

    let z = parse_timestamp_text_ms("2026-12-24T00:43:00Z", TZ_PLUS8).unwrap();
    assert_eq!(z, expected);

    // Space separator with explicit offset still parses.
    let space = parse_timestamp_text_ms("2026-12-24 08:43:00+08:00", TZ_PLUS8).unwrap();
    assert_eq!(space, expected);
}

#[test]
fn offset_less_date_uses_fallback_offset_day_boundary() {
    // A bare date is midnight in the fallback zone: +08:00 midnight is the
    // previous 16:00 UTC instant.
    let ms = parse_timestamp_text_ms("2026-12-24", TZ_PLUS8).unwrap();
    let expected = chrono::FixedOffset::east_opt(TZ_PLUS8)
        .unwrap()
        .from_local_datetime(
            &chrono::NaiveDate::from_ymd_opt(2026, 12, 24)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap(),
        )
        .single()
        .unwrap()
        .timestamp_millis();
    assert_eq!(ms, expected);

    // The read-path legacy constant is exactly +08:00.
    assert_eq!(LEGACY_TIMESTAMP_FALLBACK_OFFSET_SECS, TZ_PLUS8);

    // A different fallback offset is honoured for offset-less text.
    let utc_ms = parse_timestamp_text_ms("2026-12-24", 0).unwrap();
    let utc_midnight = chrono::NaiveDate::from_ymd_opt(2026, 12, 24)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp_millis();
    assert_eq!(utc_ms, utc_midnight);
}

#[test]
fn pure_integer_text_is_epoch_millis_and_garbage_is_none() {
    assert_eq!(
        parse_timestamp_text_ms("1766200000000", TZ_PLUS8),
        Some(1_766_200_000_000)
    );
    assert_eq!(parse_timestamp_text_ms("  ", TZ_PLUS8), None);
    assert_eq!(parse_timestamp_text_ms("not-a-date", TZ_PLUS8), None);
    assert_eq!(parse_timestamp_text_ms("2026-13-40", TZ_PLUS8), None);
}

// ---------------------------------------------------------------------------
// normalize_record_payload: write path
// ---------------------------------------------------------------------------

#[test]
fn create_converges_timestamp_bool_number_and_backfills_defaults() {
    let spec = entity_spec();
    let input = raw(serde_json::json!({
        "title": "夜炉煮雪",
        "amount": "128.5",
        "paid": "false",
        "kind": "expense",
        "spent_at": "2026-12-24T08:43:00+08:00"
    })
    .as_object()
    .unwrap()
    .clone());

    let out = normalize_record_payload("ledger", &spec, &input, true, TZ_PLUS8)
        .expect("valid payload normalizes");

    // Timestamp stored as integer millis.
    let expected_ts = chrono::DateTime::parse_from_rfc3339("2026-12-24T00:43:00Z")
        .unwrap()
        .timestamp_millis();
    assert_eq!(out["spent_at"], json!(expected_ts));
    // String number coerced; "false" converges to real bool.
    assert_eq!(out["amount"], json!(128.5_f64));
    assert_eq!(out["paid"], json!(false));
    // Default backfill.
    assert_eq!(out["note"], json!("未填写"));
    assert!(out.contains_key("note"));
}

#[test]
fn create_rejects_unknown_fields_and_missing_required_with_paths() {
    let spec = entity_spec();
    let input = raw(serde_json::json!({
        "amount": 10,
        "kind": "expense",
        "mystery": "x",
        "another": 1
    })
    .as_object()
    .unwrap()
    .clone());

    let errs = normalize_record_payload("ledger", &spec, &input, true, TZ_PLUS8)
        .expect_err("unknown + missing title must fail");
    let codes: Vec<&str> = errs.iter().map(|e| e.code).collect();
    assert!(codes.contains(&"unknown_field"), "got {codes:?}");
    assert!(codes.contains(&"required_field_missing"), "got {codes:?}");
    let mystery = errs.iter().find(|e| e.field_path == "mystery").unwrap();
    assert_eq!(mystery.entity, "ledger");
    let json_err = mystery.to_json_value();
    assert!(json_err["message"].as_str().unwrap().contains("mystery"));
}

#[test]
fn create_rejects_null_required_and_invalid_enum_and_negative_amount() {
    let spec = entity_spec();

    let null_title = raw(serde_json::json!({
        "title": Value::Null, "amount": 1, "kind": "expense"
    })
    .as_object()
    .unwrap()
    .clone());
    let errs = normalize_record_payload("ledger", &spec, &null_title, true, TZ_PLUS8).unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.code == "required_field_null" && e.field_path == "title"));

    let bad_enum = raw(serde_json::json!({
        "title": "x", "amount": 1, "kind": "transfer"
    })
    .as_object()
    .unwrap()
    .clone());
    let errs = normalize_record_payload("ledger", &spec, &bad_enum, true, TZ_PLUS8).unwrap_err();
    assert!(errs.iter().any(|e| e.field_path == "kind"));

    let negative = raw(serde_json::json!({
        "title": "x", "amount": -5, "kind": "expense"
    })
    .as_object()
    .unwrap()
    .clone());
    let errs = normalize_record_payload("ledger", &spec, &negative, true, TZ_PLUS8).unwrap_err();
    assert!(errs.iter().any(|e| e.field_path == "amount"));

    // Unparseable timestamp is a bounded field error, not a panic.
    let bad_ts = raw(serde_json::json!({
        "title": "x", "amount": 1, "kind": "expense", "spent_at": "昨天晚上"
    })
    .as_object()
    .unwrap()
    .clone());
    let errs = normalize_record_payload("ledger", &spec, &bad_ts, true, TZ_PLUS8).unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.code == "invalid_timestamp" && e.field_path == "spent_at"));
}

#[test]
fn update_is_explicit_fields_only_and_rejects_required_null() {
    let spec = entity_spec();
    let patch = raw(serde_json::json!({"paid": true})
        .as_object()
        .unwrap()
        .clone());
    let out = normalize_record_payload("ledger", &spec, &patch, false, TZ_PLUS8)
        .expect("partial update ok");
    assert_eq!(out, BTreeMap::from([("paid".to_string(), json!(true))]));

    // Null on a required field is forbidden even in update mode.
    let null_title = raw(serde_json::json!({"title": Value::Null})
        .as_object()
        .unwrap()
        .clone());
    let errs = normalize_record_payload("ledger", &spec, &null_title, false, TZ_PLUS8).unwrap_err();
    assert!(errs.iter().any(|e| e.code == "required_field_null"));

    // Null on an optional field is stored as null (clear value).
    let null_note = raw(serde_json::json!({"note": Value::Null})
        .as_object()
        .unwrap()
        .clone());
    let out = normalize_record_payload("ledger", &spec, &null_note, false, TZ_PLUS8).unwrap();
    assert_eq!(out["note"], Value::Null);
}

// ---------------------------------------------------------------------------
// hydrate_record: read-side tolerance
// ---------------------------------------------------------------------------

fn stored_record(payload: serde_json::Map<String, Value>) -> StoredRecord {
    StoredRecord {
        island_id: "ledger".into(),
        entity: "entry".into(),
        record_id: "rec_1".into(),
        schema_rev: 1,
        payload: payload.into_iter().collect(),
        field_hlcs: BTreeMap::new(),
        idx_text_1: None,
        idx_num_1: None,
        idx_ts_1: None,
        hlc_ts: "0000000000000000001".into(),
        created_at: 1,
        updated_at: 2,
        deleted_at: None,
    }
}

#[test]
fn hydrate_tolerates_legacy_timestamp_text_and_bad_values() {
    let spec = entity_spec();

    // Explicit offset text -> exact instant.
    let rec = stored_record(
        serde_json::json!({"spent_at": "2026-12-24T08:43:00+08:00"})
            .as_object()
            .unwrap()
            .clone(),
    );
    let row = hydrate_record(&rec, "entry", &spec).expect("hydration succeeds");
    let expected = chrono::DateTime::parse_from_rfc3339("2026-12-24T00:43:00Z")
        .unwrap()
        .timestamp_millis();
    assert_eq!(row["spent_at"], HolmValue::TimestampMs(expected));

    // Offset-less date -> +08:00 day boundary.
    let rec = stored_record(
        serde_json::json!({"spent_at": "2026-12-24"})
            .as_object()
            .unwrap()
            .clone(),
    );
    let row = hydrate_record(&rec, "entry", &spec).unwrap();
    let boundary = chrono::FixedOffset::east_opt(TZ_PLUS8)
        .unwrap()
        .from_local_datetime(
            &chrono::NaiveDate::from_ymd_opt(2026, 12, 24)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap(),
        )
        .single()
        .unwrap()
        .timestamp_millis();
    assert_eq!(row["spent_at"], HolmValue::TimestampMs(boundary));

    // Garbage timestamp degrades to Null (field has no default) instead of
    // failing the whole island query/startup.
    let rec = stored_record(
        serde_json::json!({"spent_at": "not-a-date", "title": "存活"})
            .as_object()
            .unwrap()
            .clone(),
    );
    let row = hydrate_record(&rec, "entry", &spec).expect("bad timestamp is non-fatal");
    assert_eq!(row["spent_at"], HolmValue::Null);
    assert_eq!(row["title"], HolmValue::Text("存活".to_string()));

    // A schema default is used when the legacy value is unparseable.
    let mut with_default = spec.clone();
    with_default.fields.get_mut("spent_at").unwrap().default = Some(HolmValue::Int(42));
    let row = hydrate_record(&rec, "entry", &with_default).unwrap();
    assert_eq!(row["spent_at"], HolmValue::Int(42));
}

#[test]
fn field_type_metadata_is_timestamp() {
    // Guard against accidental spec drift in the fixture itself.
    assert_eq!(
        entity_spec().fields["spent_at"].field_type,
        FieldType::Timestamp
    );
}
