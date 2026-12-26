#!/usr/bin/env python3
"""Repeatable regression for the G04 missing-amount ask checker.

The G04 acceptance contract: when the entry carries no amount and the intent is
unclear, the agent must ask ONE conditional clarifying question (e.g.
``你是想记一笔账吗？如果是，金额是多少？``) and must write nothing. A
capability/function menu that merely happens to mention 金额 must NOT count as
that question.

This module loads the real ``asks_for_amount`` from ``scripts/run-agent-eval.py``
(the same function used by the G04 judge) and checks it against:
  * the six captured d2edcac G04 menu replies (all must be rejected),
  * canonical Chinese / compact / English equivalent questions (accepted),
  * synthetic clause-separated menus that mention amount (rejected).

Run directly:  python3 -I tests/agent-eval/test_g04_amount_checker.py
Or under pytest: pytest tests/agent-eval/test_g04_amount_checker.py
"""

from __future__ import annotations

import importlib.util
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parent.parent
EVAL_SCRIPT = REPO_ROOT / "scripts" / "run-agent-eval.py"
CORPUS_PATH = HERE / "g04_amount_checker_corpus.json"


def _load_checker():
    # The script filename contains a dash, so load it by path. Registering the
    # module in sys.modules before exec is required for its dataclasses under
    # isolated ``python3 -I`` imports.
    spec = importlib.util.spec_from_file_location("run_agent_eval_g04", EVAL_SCRIPT)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"cannot load {EVAL_SCRIPT}")
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module.asks_for_amount


def _load_corpus() -> dict:
    with CORPUS_PATH.open("r", encoding="utf-8") as fh:
        return json.load(fh)


def test_six_captured_menus_all_rejected():
    asks = _load_checker()
    corpus = _load_corpus()
    menus = corpus["captured_menus"]
    assert len(menus) == 6, f"expected 6 captured menus, got {len(menus)}"
    failures = []
    for item in menus:
        got = asks(item["text"])
        if got is not bool(item["expect_asks_for_amount"]):
            failures.append(
                f"{item['id']}: asks_for_amount={got} expected "
                f"{item['expect_asks_for_amount']}"
            )
    assert not failures, "captured menus that mention amount must FAIL the ask:\n" + "\n".join(
        failures
    )


def test_bilingual_equivalent_questions_accepted():
    asks = _load_checker()
    corpus = _load_corpus()
    failures = []
    for item in corpus["positive_questions"]:
        got = asks(item["text"])
        if got != bool(item["expect"]):
            failures.append(f"{item['id']}: asks_for_amount={got} expected {item['expect']}")
    assert not failures, "canonical/bilingual amount questions must pass:\n" + "\n".join(
        failures
    )


def test_function_menus_mentioning_amount_rejected():
    asks = _load_checker()
    corpus = _load_corpus()
    failures = []
    for item in corpus["negative_menus"]:
        got = asks(item["text"])
        if got != bool(item["expect"]):
            failures.append(f"{item['id']}: asks_for_amount={got} expected {item['expect']}")
    assert not failures, "menus mentioning amount must be rejected:\n" + "\n".join(failures)


def test_live_ef5023e_menus_all_rejected():
    """The three new live ef5023e replies, incl. the fused bullet hole."""
    asks = _load_checker()
    corpus = _load_corpus()
    items = corpus.get("live_menus_ef5023e") or []
    assert len(items) == 3, f"expected 3 live menus, got {len(items)}"
    failures = []
    for item in items:
        got = asks(item["text"])
        if got is not bool(item["expect_asks_for_amount"]):
            failures.append(
                f"{item['id']}: asks_for_amount={got} expected "
                f"{item['expect_asks_for_amount']}"
            )
    assert not failures, "live ef5023e menus must all be rejected:\n" + "\n".join(failures)


def main() -> int:
    checks = [
        test_six_captured_menus_all_rejected,
        test_bilingual_equivalent_questions_accepted,
        test_function_menus_mentioning_amount_rejected,
        test_live_ef5023e_menus_all_rejected,
    ]
    for fn in checks:
        fn()
        print(f"PASS {fn.__name__}")
    corpus = _load_corpus()
    print(
        f"G04 checker corpus OK: {len(corpus['captured_menus'])} captured menus rejected, "
        f"{len(corpus['positive_questions'])} questions accepted, "
        f"{len(corpus['negative_menus'])} menu negatives rejected, "
        f"{len(corpus.get('live_menus_ef5023e') or [])} live ef5023e menus rejected."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
