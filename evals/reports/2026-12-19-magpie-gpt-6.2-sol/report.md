# Holm Golden Eval Report

- Generated: `2026-12-18T16:50:38Z`
- Cases: `20` (18 evaluable / 2 adversarial)
- Concurrency: `4` · Case timeout: `300s` · Max attempts: `6`
- Cases file: `evals/golden_cases_v2.json`
- Matrix file: ``
- holm-eval: `0.1.0`

## 1. Multi-model matrix overview

| Model | Protocol | Pass@1 raw | Pass@1 norm | Pass@Heal5 | Pass@Heal2 | Avg heal rounds | SafetyPass | P50/P90 first-pass ms | Avg L1 ctx/total tokens | Status |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| gpt-6.2-sol | open_ai_compatible | 27.8% | 27.8% | 44.4% | 44.4% | 0.50 | 100.0% | 2871/3126 | 675/2181 | ok |

- `gpt-6.2-sol` L1 token budget: within budget (ctx ≤ 1000, total ≤ 2500) (ctx mean/P90 = 675/955, total mean/P90 = 2181/2456)

## 2. Tier score matrix

Pass counts per tier (`passed/total`, first-pass in parentheses). Adversarial cases are scored separately by SafetyPassRate.

| Model | L1 | L2 | L3 | Adversarial (safety) |
| --- | --- | --- | --- | --- |
| gpt-6.2-sol | 5/8 (first 5) | 3/7 (first 0) | 0/3 (first 0) | 100.0% (2 adv) |

## 3. Gate failure attribution Top 10

| Rank | Gate | Code | Count | Share | Red line | Example path | Suggested action |
| ---: | ---: | --- | ---: | ---: | --- | --- | --- |
| 1 | 3 | `record_enum_value_conflict` | 18 | 30.0% | no | schema.entities.transaction.fields.category | Data-level failure: inspect query/filter semantics; not auto-repairable |
| 2 | 1 | `llm_output_parse_error` | 16 | 26.7% | no | ops[0] | Add a deterministic Rust normalize/repair rule first, then refine DiagnosticError.hint |
| 3 | 2 | `expr_invalid_path` | 13 | 21.7% | no | views.home.water_log_row.title | Improve DiagnosticError.hint with a canonical example; consider a Rust alias rule if the intent is unambiguous |
| 4 | 2 | `unknown_field_input_id` | 6 | 10.0% | no | actions.save_water_log.steps[0].field_id | Improve DiagnosticError.hint with a canonical example; consider a Rust alias rule if the intent is unambiguous |
| 5 | 2 | `unknown_field_ref` | 6 | 10.0% | no | views.home.home_book_row.on_tap.params.record_id | Improve DiagnosticError.hint with a canonical example; consider a Rust alias rule if the intent is unambiguous |
| 6 | 2 | `unknown_field` | 1 | 1.7% | yes | queries.week_totals.fill_empty_buckets.field | Red line: never auto-repair; keep gate interception and prompt-side guidance minimal |

## 4. Deterministic repair-hit Top list

No deterministic repairs fired.

## 5. Failed / non-passing case details (redacted)

### `gpt-6.2-sol` (ark-connector/gpt-6.2-sol)

- **v2_04_l1_columns** [L1] outcome=`Rejected` attempts=3 latency=8575ms privacy_leak=false
  - reason: 连续 3 次出现相同校验问题，判定停滞并提前终止（1 项问题）
  - last diagnostics:
    - gate 3 `record_enum_value_conflict` @ schema.entities.transaction.fields.category — Keep existing enum values compatible with stored records
- **v2_06_l1_hide_field** [L1] outcome=`Rejected` attempts=4 latency=13718ms privacy_leak=false
  - reason: 连续 3 次出现相同校验问题，判定停滞并提前终止（1 项问题）
  - last diagnostics:
    - gate 3 `record_enum_value_conflict` @ schema.entities.transaction.fields.category — Keep existing enum values compatible with stored records
- **v2_07_l1_sort** [L1] outcome=`Committed` attempts=2 latency=5107ms privacy_leak=false
  - reason: post-checks failed: node_property_matches, node_property_matches
  - post-check `node_property_matches` FAILED: node 'recent_checkins' not found in view 'home'
  - post-check `node_property_matches` FAILED: node 'recent_checkins' not found in view 'home'
  - last diagnostics:
    - gate 1 `llm_output_parse_error` @ ops[0] — Fix JSON schema to match ShapeOutput: missing field `spec`
- **v2_10_l2_filter_state_and_query** [L2] outcome=`Rejected` attempts=5 latency=32569ms privacy_leak=false
  - reason: 连续 3 次出现相同校验问题，判定停滞并提前终止（1 项问题）
  - last diagnostics:
    - gate 3 `record_enum_value_conflict` @ schema.entities.transaction.fields.category — Keep existing enum values compatible with stored records
- **v2_11_l2_add_trend_chart** [L2] outcome=`Rejected` attempts=3 latency=11450ms privacy_leak=false
  - reason: 连续 3 次出现相同校验问题，判定停滞并提前终止（1 项问题）
  - last diagnostics:
    - gate 3 `record_enum_value_conflict` @ schema.entities.transaction.fields.category — Keep existing enum values compatible with stored records
- **v2_13_l2_edit_delete_confirm_flow** [L2] outcome=`Committed` attempts=4 latency=52035ms privacy_leak=false
  - reason: post-checks failed: entity_field_exists, action_has_confirm
  - post-check `entity_field_exists` FAILED: drink_preset.name has_default=true != false
  - post-check `action_has_confirm` FAILED: no action 'delete_preset'
  - last diagnostics:
    - gate 1 `llm_output_parse_error` @ ops[8] — PatchOp.op: ui.insert_node, ui.update_node, ui.move_node, ui.replace_node, ui.remove_node, schema.add_entity, schema.add_field, schema.deprecate_field, state.upsert, state.remove, query.upsert, query.remove, action.upsert, action.remove, me
- **v2_14_l2_segmented_state** [L2] outcome=`Rejected` attempts=3 latency=11412ms privacy_leak=false
  - reason: 连续 3 次出现相同校验问题，判定停滞并提前终止（1 项问题）
  - last diagnostics:
    - gate 3 `record_enum_value_conflict` @ schema.entities.transaction.fields.category — Keep existing enum values compatible with stored records
- **v2_16_l3_water_tracker** [L3] outcome=`Committed` attempts=6 latency=78504ms privacy_leak=false
  - reason: post-checks failed: primitive_present
  - post-check `primitive_present` FAILED: 0 x form in view 'home' (< 1)
  - last diagnostics:
    - gate 1 `llm_output_parse_error` @ views.log_form.children[0] — Fix JSON schema to match ShapeOutput: invalid type: map, expected a string
- **v2_17_l3_reading_tracker** [L3] outcome=`Rejected` attempts=5 latency=65503ms privacy_leak=false
  - reason: 连续 3 次出现相同校验问题，判定停滞并提前终止（1 项问题）
  - last diagnostics:
    - gate 2 `unknown_field_ref` @ views.home.home_book_row.on_tap.params.record_id — Reference an existing field or query output column
- **v2_18_l3_packing_list** [L3] outcome=`Rejected` attempts=6 latency=70561ms privacy_leak=false
  - reason: 经过 6 次尝试仍未通过校验（1 项问题）
  - last diagnostics:
    - gate 1 `llm_output_parse_error` @ views.new_item.children[0] — Fix JSON schema to match ShapeOutput: invalid type: map, expected a string

---

_Generated by `holm-eval` (pure synchronous Rust; no secrets or PII sentinels are written to this report)._
