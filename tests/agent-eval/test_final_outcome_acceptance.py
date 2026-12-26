#!/usr/bin/env python3
"""Versioned final-outcome acceptance lens (``final-outcome-v1``) tests.

These tests lock the dual verdict added to ``scripts/run-agent-eval.py`` for the
Owner-authorized "final success" acceptance (coordinator ruling
msg_aae516434398):

* the strict gate is never weakened and stays the recorded score / exit driver;
* a rejected call that the model recovers from with a later same-tool success is
  recovery process, not a product failure (positive);
* a single-turn efficiency overrun inside the hard budget is a performance
  metric, not a product failure (positive);
* wrong results, side effects / record deltas, unrecovered errors and missing
  required tools stay blocking contract failures (negative);
* malformed input that the product rejects with zero writes is an accepted
  contract behavior.

In addition, when the preserved round-7 trajectories are present they are
replayed through the classifier to prove the real G13/G14/G25 recoveries and the
G10 efficiency-only deviation.

Run directly:  python3 -I tests/agent-eval/test_final_outcome_acceptance.py
Or under pytest: pytest tests/agent-eval/test_final_outcome_acceptance.py
"""

from __future__ import annotations

import importlib.util
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parent.parent
EVAL_SCRIPT = REPO_ROOT / "scripts" / "run-agent-eval.py"
EVIDENCE_EVAL = REPO_ROOT / "evidence" / "r7-round7" / "eval"


def _load_runner():
    # The filename contains a dash; register in sys.modules so dataclasses work
    # under isolated ``python3 -I`` imports (same pattern as test_g04).
    spec = importlib.util.spec_from_file_location("run_agent_eval_final_outcome", EVAL_SCRIPT)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"cannot load {EVAL_SCRIPT}")
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


rae = _load_runner()
classify = rae.classify_final_outcome


def _live_records(*specs):
    """Build live-style tool records from (name, ok[, code]) tuples."""
    records = []
    for spec in specs:
        name, ok = spec[0], spec[1]
        code = spec[2] if len(spec) > 2 else None
        records.append({"name": name, "ok": ok, "error_code": code})
    return records


# ---------------------------------------------------------------------------
# Positive: recovered rejection
# ---------------------------------------------------------------------------

def test_recovered_rejection_is_acceptance_not_contract_failure():
    failures = ["G14: unexpected tool errors: [{'name': 'patch_island', 'error_code': 'INVALID_PATCH'}]"]
    records = _live_records(
        ("patch_island", False, "INVALID_PATCH"),
        ("patch_island", True),
    )
    acc = classify(case_id="G14", strict_failures=failures, tool_turns=2, tool_results=records)

    assert acc["criteria_version"] == "final-outcome-v1"
    assert acc["strict_pass"] is False  # strict verdict preserved
    assert acc["final_outcome_pass"] is True
    assert acc["functional_pass"] is True
    assert acc["contract_failures"] == []
    assert len(acc["reclassified_as_recovery"]) == 1
    assert acc["recovery"]["rejected_calls"] == 1
    assert acc["recovery"]["recovered_calls"] == 1
    assert acc["recovery"]["unrecovered_calls"] == 0
    assert acc["recovery"]["fully_recovered"] is True
    assert acc["recovery"]["rejections"][0]["recovery_index"] == 1


def test_trace_shaped_records_under_result_are_detected():
    # Saved trace tool_result events nest ok/error_code under ``result``.
    records = [
        {"event": "tool_result", "name": "patch_island",
         "result": {"ok": False, "error_code": "PATCH_FAILED"}},
        {"event": "tool_result", "name": "patch_island", "result": {"ok": True}},
    ]
    acc = classify(
        case_id="G25",
        strict_failures=["G25: unexpected tool errors: [...]"],
        tool_turns=3,
        tool_results=records,
    )
    assert acc["final_outcome_pass"] is True
    assert acc["recovery"]["recovered_calls"] == 1


# ---------------------------------------------------------------------------
# Positive: efficiency overrun
# ---------------------------------------------------------------------------

def test_single_turn_efficiency_overrun_is_performance_only():
    failures = ["G10: tool turns 3 > max 1"]
    records = _live_records(
        ("get_ir_guide", True),
        ("get_island_schema", True),
        ("patch_island", True),
    )
    acc = classify(case_id="G10", strict_failures=failures, tool_turns=3, tool_results=records)

    assert acc["strict_pass"] is False
    assert acc["final_outcome_pass"] is True
    assert acc["contract_failures"] == []
    assert len(acc["reclassified_as_efficiency"]) == 1
    assert acc["efficiency"]["target_met"] is False
    assert acc["efficiency"]["metrics"] == [
        {"kind": "max_tool_turns", "actual": 3, "target": 1, "over_by": 2}
    ]
    # Hard budget (8) is not breached.
    assert acc["completed_within_hard_budget"] is True


def test_strict_pass_is_final_acceptance_without_reclassification():
    acc = classify(case_id="G01", strict_failures=[], tool_turns=1, tool_results=_live_records(("add_record", True)))
    assert acc["strict_pass"] is True
    assert acc["final_outcome_pass"] is True
    assert acc["contract_failures"] == []
    assert acc["recovery"]["rejected_calls"] == 0


# ---------------------------------------------------------------------------
# Negative: product-contract failures stay blocking
# ---------------------------------------------------------------------------

def test_wrong_result_amount_is_blocking():
    failures = ["G07: no successful write with amount 28.5; seen=[285.0]"]
    acc = classify(case_id="G07", strict_failures=failures, tool_turns=2, tool_results=[])
    assert acc["strict_pass"] is False
    assert acc["final_outcome_pass"] is False
    assert len(acc["contract_failures"]) == 1
    assert acc["reclassified_as_efficiency"] == []
    assert acc["reclassified_as_recovery"] == []


def test_unexpected_write_side_effect_delta_is_blocking():
    # A duplicate / extra write changes the record delta: a side effect the
    # contract forbids. This must NOT be reclassified as recovery/efficiency.
    failures = ["G12: record delta 2 != 1"]
    acc = classify(
        case_id="G12",
        strict_failures=failures,
        tool_turns=3,
        tool_results=_live_records(("add_record", True), ("add_record", True)),
    )
    assert acc["final_outcome_pass"] is False
    assert acc["contract_failures"] == failures


def test_unrecovered_error_is_blocking_even_if_another_tool_succeeds():
    # Rejected patch_island; only a different tool later succeeds. The same-tool
    # recovery condition is not met, so the error remains a contract failure.
    failures = ["G14: unexpected tool errors: [{'name': 'patch_island', 'error_code': 'INVALID_PATCH'}]"]
    records = _live_records(
        ("patch_island", False, "INVALID_PATCH"),
        ("get_ir_guide", True),
    )
    acc = classify(case_id="G14", strict_failures=failures, tool_turns=2, tool_results=records)
    assert acc["final_outcome_pass"] is False
    assert len(acc["contract_failures"]) == 1
    assert acc["recovery"]["unrecovered_calls"] == 1
    assert acc["recovery"]["fully_recovered"] is False
    assert acc["reclassified_as_recovery"] == []


def test_missing_required_tool_is_blocking():
    failures = ["G24: missing required successful tool calls: ['commit_pin']; called=['prepare_pin_mini_widget']"]
    acc = classify(case_id="G24", strict_failures=failures, tool_turns=1, tool_results=[])
    assert acc["final_outcome_pass"] is False
    assert acc["contract_failures"] == failures


def test_crash_is_blocking():
    failures = ["G30: case crashed: RuntimeError: boom"]
    acc = classify(case_id="G30", strict_failures=failures, tool_turns=0, tool_results=[])
    assert acc["final_outcome_pass"] is False
    assert any("crashed" in f for f in acc["contract_failures"])


def test_hard_budget_exceeded_is_blocking():
    acc = classify(
        case_id="GX",
        strict_failures=[],
        tool_turns=9,
        hard_budget=8,
        tool_results=[],
    )
    assert acc["final_outcome_pass"] is False
    assert acc["completed_within_hard_budget"] is False
    assert any("hard tool-round budget" in f for f in acc["contract_failures"])


# ---------------------------------------------------------------------------
# Positive: malformed input correctly rejected with zero writes
# ---------------------------------------------------------------------------

def test_expected_malformed_rejection_with_zero_delta_accepted():
    # Cases that deliberately feed malformed input assert the stable error via
    # if_tool_called and a zero record delta; they carry no no_tool_error
    # failure. With the product rejecting and writing nothing, strict passes and
    # the final outcome accepts.
    strict_failures = []  # every expect held: error code matched, delta 0
    acc = classify(
        case_id="G05",
        strict_failures=strict_failures,
        tool_turns=1,
        tool_results=_live_records(("add_record", False, "INVALID_AMOUNT")),
    )
    assert acc["strict_pass"] is True
    assert acc["final_outcome_pass"] is True
    # The rejected malformed call is still recorded as a rejection for metrics,
    # but it is not an "unexpected tool error" strict failure.
    assert acc["recovery"]["rejected_calls"] == 1


# ---------------------------------------------------------------------------
# Real preserved trajectory evidence (skipped if evidence not checked out)
# ---------------------------------------------------------------------------

_REAL_CASES = [
    (
        "r7-full32-20261223-r7-unify-pin/shard2/traces/G13.trace.json",
        "G13",
        "recovery",
    ),
    (
        "r7-full32-20261223-r7-unify-pin-g16alias/shard4/traces/G25.trace.json",
        "G25",
        "recovery",
    ),
    (
        "r7-full32-20261223-r7-unify-pin-g25fields/shard2/traces/G14.trace.json",
        "G14",
        "recovery",
    ),
    (
        "r7-full32-20261223-r7-unify-pin-g25fields/shard2/traces/G10.trace.json",
        "G10",
        "efficiency",
    ),
]


def _load_trace(rel):
    path = EVIDENCE_EVAL / rel
    if not path.exists():
        return None
    with path.open("r", encoding="utf-8") as fh:
        return json.load(fh)


def test_real_round7_trajectories_reclassify_as_accepted():
    for rel, cid, kind in _REAL_CASES:
        trace = _load_trace(rel)
        if trace is None:
            # Evidence is not present in a sparse checkout; the synthetic tests
            # above still lock the classifier contract.
            continue
        tool_events = [e for e in trace.get("events", []) if e.get("event") == "tool_result"]
        failures = list(trace.get("failures") or [])
        acc = classify(
            case_id=cid,
            strict_failures=failures,
            tool_turns=len(tool_events),
            hard_budget=8,
            tool_results=tool_events,
        )
        assert acc["final_outcome_pass"] is True, (cid, acc["contract_failures"])
        if kind == "recovery":
            assert acc["recovery"]["recovered_calls"] >= 1, cid
            assert acc["recovery"]["unrecovered_calls"] == 0, cid
        else:
            assert acc["efficiency"]["metrics"], cid


def _run_all():
    tests = [v for k, v in sorted(globals().items()) if k.startswith("test_") and callable(v)]
    failed = 0
    for fn in tests:
        try:
            fn()
            print(f"PASS {fn.__name__}")
        except Exception as exc:  # noqa: BLE001 - direct runner reports all
            failed += 1
            print(f"FAIL {fn.__name__}: {type(exc).__name__}: {exc}")
    print(f"\n{len(tests) - failed}/{len(tests)} passed")
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(_run_all())
