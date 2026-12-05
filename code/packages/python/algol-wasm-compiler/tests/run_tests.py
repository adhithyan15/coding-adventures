"""Unified TAP v14 test runner for ``algol-wasm-compiler``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_algol_wasm_cli  # noqa: E402
import test_algol_wasm_compiler  # noqa: E402
import test_algol_wasm_fixtures  # noqa: E402
import test_algol_wasm_surface_audit  # noqa: E402


def build_suite() -> Suite:
    """Collect all CLI, compiler, fixture, and surface-audit tests into one Suite."""
    suite = Suite()
    test_algol_wasm_cli.register(suite)
    test_algol_wasm_compiler.register(suite)
    test_algol_wasm_fixtures.register(suite)
    test_algol_wasm_surface_audit.register(suite)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
