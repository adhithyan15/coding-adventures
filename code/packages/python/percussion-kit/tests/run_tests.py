"""Unified TAP v14 test runner for ``percussion-kit``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_hostile_inputs  # noqa: E402
import test_noise_domain  # noqa: E402
import test_pbt  # noqa: E402
import test_percussion_kit  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all percussion-kit tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_hostile_inputs,
        test_noise_domain,
        test_pbt,
        test_percussion_kit,
    ):
        register_module(suite, mod)
        reg_param = getattr(mod, "register_parametrized", None)
        if callable(reg_param):
            reg_param(suite)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
