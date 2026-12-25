"""Unified TAP v14 test runner for ``hamurabi``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_conformance  # noqa: E402
import test_hamurabi  # noqa: E402
from _harness import sanitize_test_id, wrap_test  # noqa: E402


def build_suite() -> Suite:
    """Collect all hamurabi tests into one deterministic Suite."""
    suite = Suite()
    for idx, case in enumerate(test_conformance.load_fixtures()):
        case_id = sanitize_test_id(str(case.get("id", idx)))

        def _call_case(c: dict = case) -> None:
            test_conformance.test_case_conformance(c)

        suite.add(f"test_conformance/{case_id}", wrap_test(_call_case))

    for name, obj in list(test_hamurabi.__dict__.items()):
        if name.startswith("test_") and callable(obj):
            suite.add(f"test_hamurabi/{name}", wrap_test(obj))

    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
