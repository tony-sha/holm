use holm_agent_bridge::{
    estimate_tokens, normalize_output, NormalizeContext, ShapeMode, ShapeRequest, ShapeStep,
    ShaperSessionStore, MAX_DEGRADATION_NOTE_CHARS, MAX_UNSUPPORTED_ALTERNATIVES,
    SHAPER_PROMPT_TOKEN_BASELINE, SHAPER_PROMPT_TOKEN_LIMIT, SHAPER_SYSTEM_PROMPT,
};
use holm_storage::HolmStorage;

const NOW_MS: i64 = 1_766_000_000_000;
const TZ_OFFSET_SECS: i32 = 8 * 3600;

fn open_seeded_storage() -> HolmStorage {
    let storage = HolmStorage::open_in_memory().expect("open in-memory storage");
    let seed_json = include_str!("../../../seeds/caffeine_tracker.json");
    storage
        .install_deterministic_seed(
            "caffeine_tracker",
            "咖啡因追踪",
            seed_json,
            "seed",
            NOW_MS - 10_000,
        )
        .expect("install seed");
    storage
}

#[test]
fn shaper_system_prompt_stays_within_ratchet_budget_and_mentions_boundary_protocol() {
    let tokens = estimate_tokens(SHAPER_SYSTEM_PROMPT);
    assert!(
        tokens <= SHAPER_PROMPT_TOKEN_BASELINE,
        "SHAPER_SYSTEM_PROMPT grew to {tokens} > baseline {SHAPER_PROMPT_TOKEN_BASELINE}"
    );
    assert!(tokens <= SHAPER_PROMPT_TOKEN_LIMIT);
    assert!(SHAPER_SYSTEM_PROMPT.contains("unsupported"));
    assert!(SHAPER_SYSTEM_PROMPT.contains("degradation_note"));
}

#[test]
fn unsupported_capability_terminates_on_first_round_with_zero_retries_and_sanitization() {
    let storage = open_seeded_storage();
    let store = ShaperSessionStore::new();
    let begin = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::CreateIsland,
                instruction: "帮我做一个能调用摄像头扫码并自动发邮件给 alice@example.com 的应用"
                    .to_string(),
            },
        )
        .expect("begin_shape");
    let ShapeStep::NeedLlm {
        session_id,
        attempt,
        ..
    } = begin
    else {
        panic!("expected NeedLlm on begin_shape");
    };
    assert_eq!(attempt, 1);

    let raw = r#"```json
{
  "kind": "unsupported_capability",
  "reason": "当前离线沙箱无法调用摄像头扫码或发送邮件给 alice@example.com，密钥 sk-1234567890abcdef。\n也不能连接外部服务 13800138000。",
  "extra_noise": true,
  "alternatives": [
    {"label": "手动录入清单", "prompt": "做一个支持手动输入条码和名称的本地清单", "junk": 1},
    {"label": "", "prompt": "空标签应该被过滤"},
    {"label": "记录外发草稿", "prompt": "创建一个用于记录待发邮件主题和联系人的本地草稿岛"},
    {"label": "扫码替代方案", "prompt": "建一个本地物品编码登记与搜索小岛"},
    {"label": "第四条会被截断", "prompt": "这条不应保留"}
  ]
}
```"#;

    let traced = store
        .step_shape_with_trace(&storage, &session_id, raw, NOW_MS, TZ_OFFSET_SECS)
        .expect("step_shape_with_trace");
    assert_eq!(traced.trace.attempt, 1);
    assert!(
        traced.trace.diagnostics.is_empty(),
        "unsupported must not count as Gate 1/2/3 failure: {:?}",
        traced.trace.diagnostics
    );
    assert_eq!(
        store.active_session_count(),
        0,
        "session must be cleaned up immediately on unsupported round 1"
    );

    match traced.step {
        ShapeStep::UnsupportedCapability {
            reason,
            alternatives,
        } => {
            assert!(!reason.contains('\n'), "reason must be single-line");
            assert!(!reason.contains("alice@example.com"));
            assert!(reason.contains("<email>"));
            assert!(!reason.contains("sk-1234567890abcdef"));
            assert!(reason.contains("<redacted>"));
            assert!(!reason.contains("13800138000"));
            assert!(reason.contains("<num>"));
            assert_eq!(alternatives.len(), MAX_UNSUPPORTED_ALTERNATIVES);
            assert_eq!(alternatives[0].label, "手动录入清单");
            assert_eq!(alternatives[1].label, "记录外发草稿");
            assert_eq!(alternatives[2].label, "扫码替代方案");
        }
        other => panic!("expected UnsupportedCapability, got {other:?}"),
    }
}

#[test]
fn unsupported_capability_in_refine_preserves_prior_validated_preview() {
    let storage = open_seeded_storage();
    let store = ShaperSessionStore::new();
    let ShapeStep::NeedLlm { session_id, .. } = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::PatchIsland {
                    island_id: "caffeine_tracker".to_string(),
                    selected_ir_node_id: None,
                },
                instruction: "把主卡片换成警告色".to_string(),
            },
        )
        .expect("begin")
    else {
        panic!("expected NeedLlm");
    };

    let patch_raw = r#"{
      "kind": "patch",
      "summary": "调整主卡片色调",
      "degradation_note": "已用原生卡片警告色调呈现高摄入提醒。",
      "ops": [
        {
          "op": "ui.update_node",
          "view_id": "home",
          "node_id": "card_active_mg",
          "props_patch": { "tone": "warning" }
        }
      ]
    }"#;
    let preview = store
        .step_shape(&storage, &session_id, patch_raw, NOW_MS, TZ_OFFSET_SECS)
        .expect("preview");
    match preview {
        ShapeStep::ReadyForPreview {
            degradation_note, ..
        } => {
            assert_eq!(
                degradation_note.as_deref(),
                Some("已用原生卡片警告色调呈现高摄入提醒。")
            );
        }
        other => panic!("expected ReadyForPreview, got {other:?}"),
    }

    // Follow-up refine asks for out-of-sandbox capability; session keeps prior preview committable!
    let refine_step = store
        .refine_shape(&session_id, "接入后台实时推送告警邮件", None)
        .expect("refine");
    assert!(matches!(refine_step, ShapeStep::NeedLlm { .. }));

    let unsupported_step = store
        .step_shape(
            &storage,
            &session_id,
            r#"{"kind":"unsupported","reason":"不支持后台推送和发邮件。","alternatives":[{"label":"改成首页提醒条","prompt":"在首页增加超过 400mg 的静态警告提示条"}]}"#,
            NOW_MS + 100,
            TZ_OFFSET_SECS,
        )
        .expect("step unsupported");
    assert!(matches!(
        unsupported_step,
        ShapeStep::UnsupportedCapability { .. }
    ));

    // Prior validated preview must still be committable with zero degradation_note leaked into patch JSON.
    let rev = store
        .commit_shape(&storage, &session_id, NOW_MS + 200)
        .expect("commit prior preview");
    assert!(rev
        .patch_json
        .as_deref()
        .is_some_and(|p| !p.contains("degradation_note")));
}

#[test]
fn degradation_note_is_normalized_redacted_truncated_and_dropped_when_empty() {
    let long_suffix = "甲".repeat(220);
    let raw = format!(
        r#"{{"kind":"patch","summary":"改用趋势图","degradationNote":"已将热力图改为近7日趋势图，联系 bob@example.com，token ghp_1234567890abcdef。\n{long_suffix}","ops":[]}}"#
    );
    let normalized = normalize_output(&raw, &NormalizeContext::default()).expect("normalize");
    let note = normalized
        .value
        .get("degradation_note")
        .and_then(|v| v.as_str())
        .expect("degradation_note string");
    assert!(!note.contains('\n'));
    assert!(!note.contains("bob@example.com"));
    assert!(note.contains("<email>"));
    assert!(!note.contains("ghp_1234567890abcdef"));
    assert!(note.contains("<redacted>"));
    assert!(
        note.chars().count() <= MAX_DEGRADATION_NOTE_CHARS,
        "note length {} > {MAX_DEGRADATION_NOTE_CHARS}",
        note.chars().count()
    );
    assert!(note.ends_with('…'));

    let empty_raw = r#"{"kind":"patch","summary":"s","degradation_note":"   \n\t  ","ops":[]}"#;
    let empty_norm = normalize_output(empty_raw, &NormalizeContext::default()).expect("normalize");
    assert!(empty_norm.value.get("degradation_note").is_none());
}
