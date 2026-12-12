"""Combined TAP v14 test runner for cas-list-operations."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_basics  # noqa: E402
import test_map_apply_select  # noqa: E402
import test_range_and_part  # noqa: E402
from _bootstrap_helpers import register_module  # noqa: E402
from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402


def build_suite() -> Suite:
    """Register all cas-list-operations tests on a deterministic TAP v14 Suite."""
    suite = Suite()
    for mod_name, module in (
        ("test_basics", test_basics),
        ("test_map_apply_select", test_map_apply_select),
        ("test_range_and_part", test_range_and_part),
    ):
        register_module(suite, mod_name, module)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
