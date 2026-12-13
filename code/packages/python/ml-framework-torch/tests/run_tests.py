"""Unified TAP v14 test runner for ``ml-framework-torch``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_activations  # noqa: E402
import test_data  # noqa: E402
import test_dropout  # noqa: E402
import test_embedding  # noqa: E402
import test_functional  # noqa: E402
import test_integration  # noqa: E402
import test_linear  # noqa: E402
import test_loss  # noqa: E402
import test_module  # noqa: E402
import test_normalization  # noqa: E402
import test_optimizers  # noqa: E402
import test_sequential  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all ml-framework-torch tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_activations,
        test_data,
        test_dropout,
        test_embedding,
        test_functional,
        test_integration,
        test_linear,
        test_loss,
        test_module,
        test_normalization,
        test_optimizers,
        test_sequential,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
