"""Unified TAP v14 test runner for ``compute-runtime``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_command_buffer  # noqa: E402
import test_command_queue  # noqa: E402
import test_execution  # noqa: E402
import test_instance  # noqa: E402
import test_memory  # noqa: E402
import test_pipeline  # noqa: E402
import test_sync  # noqa: E402
import test_validation  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all compute-runtime tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_command_buffer,
        test_command_queue,
        test_execution,
        test_instance,
        test_memory,
        test_pipeline,
        test_sync,
        test_validation,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
