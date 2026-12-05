"""Unified TAP v14 test runner for ``wasm-execution``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_control  # noqa: E402
import test_decoder  # noqa: E402
import test_engine  # noqa: E402
import test_instructions  # noqa: E402
import test_linear_memory  # noqa: E402
import test_values  # noqa: E402
import test_wasm_execution  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all wasm-execution tests into one deterministic ``Suite``."""
    suite = Suite()
    for mod in (
        test_wasm_execution,
        test_values,
        test_linear_memory,
        test_decoder,
        test_control,
        test_instructions,
        test_engine,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
