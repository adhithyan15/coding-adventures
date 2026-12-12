"""Unified TAP v14 test runner for ``lattice-ast-to-css``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_emitter  # noqa: E402
import test_errors  # noqa: E402
import test_evaluator  # noqa: E402
import test_scope  # noqa: E402
import test_transformer  # noqa: E402
import test_v2_tier1  # noqa: E402
import test_v2_tier2  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all lattice-ast-to-css tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_emitter,
        test_errors,
        test_evaluator,
        test_scope,
        test_transformer,
        test_v2_tier1,
        test_v2_tier2,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
