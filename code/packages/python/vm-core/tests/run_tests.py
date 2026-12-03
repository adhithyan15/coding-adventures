"""Unified TAP v14 test runner for ``vm-core``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_branch_and_loop_counters  # noqa: E402
import test_coverage  # noqa: E402
import test_debug_hooks  # noqa: E402
import test_execute_traced  # noqa: E402
import test_profiler_slot_state  # noqa: E402
import test_vm_core  # noqa: E402
import test_vmcond00_phase1  # noqa: E402
import test_vmcond00_phase2  # noqa: E402
import test_vmcond00_phase3  # noqa: E402
import test_vmcond00_phase4  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all vm-core tests into one deterministic ``Suite``."""
    suite = Suite()
    for mod in (
        test_vm_core,
        test_coverage,
        test_debug_hooks,
        test_execute_traced,
        test_branch_and_loop_counters,
        test_profiler_slot_state,
        test_vmcond00_phase1,
        test_vmcond00_phase2,
        test_vmcond00_phase3,
        test_vmcond00_phase4,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
