"""Unified TAP v14 test runner for ``ml-framework-tf``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_data  # noqa: E402
import test_gradient_tape  # noqa: E402
import test_integration  # noqa: E402
import test_keras_activations  # noqa: E402
import test_keras_callbacks  # noqa: E402
import test_keras_layers  # noqa: E402
import test_keras_losses  # noqa: E402
import test_keras_metrics  # noqa: E402
import test_keras_models  # noqa: E402
import test_keras_optimizers  # noqa: E402
import test_math_ops  # noqa: E402
import test_nn  # noqa: E402
import test_random  # noqa: E402
import test_variable  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all ml-framework-tf tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_data,
        test_gradient_tape,
        test_integration,
        test_keras_activations,
        test_keras_callbacks,
        test_keras_layers,
        test_keras_losses,
        test_keras_metrics,
        test_keras_models,
        test_keras_optimizers,
        test_math_ops,
        test_nn,
        test_random,
        test_variable,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
