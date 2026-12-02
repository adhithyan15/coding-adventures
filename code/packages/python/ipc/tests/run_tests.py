"""Unified TAP v14 test runner for ``ipc``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_ipc_manager  # noqa: E402
import test_message_queue  # noqa: E402
import test_pipe  # noqa: E402
import test_shared_memory  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all ipc tests into one deterministic Suite."""
    suite = Suite()
    register_module(suite, test_ipc_manager)
    register_module(suite, test_message_queue)
    register_module(suite, test_pipe)
    register_module(suite, test_shared_memory)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
