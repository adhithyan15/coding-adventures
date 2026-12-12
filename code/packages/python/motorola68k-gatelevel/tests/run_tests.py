"""Unified TAP v14 test runner for ``motorola68k-gatelevel``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_alu  # noqa: E402
import test_bits  # noqa: E402
import test_coverage_extra  # noqa: E402
import test_decoder  # noqa: E402
import test_equivalence  # noqa: E402
import test_programs  # noqa: E402
import test_register_file  # noqa: E402
import test_simulator_coverage  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all motorola68k-gatelevel tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_alu,
        test_bits,
        test_coverage_extra,
        test_decoder,
        test_equivalence,
        test_programs,
        test_register_file,
        test_simulator_coverage,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
