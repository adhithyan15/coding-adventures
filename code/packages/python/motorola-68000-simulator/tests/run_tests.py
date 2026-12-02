"""Unified TAP v14 test runner for ``motorola-68000-simulator``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_coverage  # noqa: E402
import test_instructions  # noqa: E402
import test_programs  # noqa: E402
import test_protocol  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all motorola-68000-simulator tests into one deterministic Suite."""
    suite = Suite()
    for mod in (test_coverage, test_instructions, test_programs, test_protocol):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
