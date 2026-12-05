"""Unified TAP v14 test runner for ``jit-profiling-insights``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
_PKG_DIR = _TESTS_DIR.parent
for _p in (str(_TESTS_DIR), str(_PKG_DIR)):
    if _p not in sys.path:
        sys.path.insert(0, _p)

import test_analyze  # noqa: E402
import test_classify  # noqa: E402
import test_rank  # noqa: E402
import test_types  # noqa: E402
from _harness import register_module  # noqa: E402
from tests import conftest  # noqa: E402


def build_suite() -> Suite:
    """Collect all jit-profiling-insights tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_analyze,
        test_classify,
        test_rank,
        test_types,
    ):
        register_module(suite, mod, conftest)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
