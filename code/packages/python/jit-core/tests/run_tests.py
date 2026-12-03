"""Unified TAP v14 test runner for ``jit-core``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_cache  # noqa: E402
import test_cir  # noqa: E402
import test_deopt  # noqa: E402
import test_integration  # noqa: E402
import test_optimizer  # noqa: E402
import test_specialise  # noqa: E402
import test_tiers  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all jit-core tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_cache,
        test_cir,
        test_deopt,
        test_integration,
        test_optimizer,
        test_specialise,
        test_tiers,
    ):
        register_module(suite, mod)
        reg_param = getattr(mod, "register_parametrized", None)
        if callable(reg_param):
            reg_param(suite)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
