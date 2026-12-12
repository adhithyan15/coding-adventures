"""Unified TAP v14 test runner for ``ibm704-simulator``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_instructions  # noqa: E402
import test_programs  # noqa: E402
import test_protocol  # noqa: E402
import test_state  # noqa: E402
import test_word  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all ibm704-simulator tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_instructions,
        test_programs,
        test_protocol,
        test_state,
        test_word,
    ):
        register_module(suite, mod)
    test_word.register_parametrized(suite)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
