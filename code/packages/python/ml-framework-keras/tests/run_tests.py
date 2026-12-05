"""Unified TAP v14 test runner for ``ml-framework-keras``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_activations  # noqa: E402
import test_backend  # noqa: E402
import test_callbacks  # noqa: E402
import test_integration  # noqa: E402
import test_layers  # noqa: E402
import test_losses  # noqa: E402
import test_metrics  # noqa: E402
import test_models  # noqa: E402
import test_optimizers  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all ml-framework-keras tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_activations,
        test_backend,
        test_callbacks,
        test_integration,
        test_layers,
        test_losses,
        test_metrics,
        test_models,
        test_optimizers,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
