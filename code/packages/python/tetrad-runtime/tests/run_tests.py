"""Unified TAP v14 test runner for ``tetrad-runtime``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_compile_to_iir  # noqa: E402
import test_coverage  # noqa: E402
import test_debug_integration  # noqa: E402
import test_intel4004_backend  # noqa: E402
import test_legacy_api_parity  # noqa: E402
import test_runtime  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all tetrad-runtime tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_compile_to_iir,
        test_coverage,
        test_debug_integration,
        test_intel4004_backend,
        test_legacy_api_parity,
        test_runtime,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
