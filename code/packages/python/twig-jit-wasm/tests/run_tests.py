"""Unified TAP v14 test runner for ``twig-jit-wasm``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_real_wasm  # noqa: E402
import test_runner  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all twig-jit-wasm tests into one deterministic Suite."""
    suite = Suite()
    fixtures = {"jit_runner": test_real_wasm.make_jit_runner}
    for mod in (test_real_wasm, test_runner):
        register_module(suite, mod, fixtures=fixtures)
    test_real_wasm.register_parametrized(suite)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
