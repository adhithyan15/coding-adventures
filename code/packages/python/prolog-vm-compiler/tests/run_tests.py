"""Unified TAP v14 test runner for ``prolog-vm-compiler``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_prolog_bytecode_vm_stress  # noqa: E402
import test_prolog_vm_capabilities  # noqa: E402
import test_prolog_vm_cli  # noqa: E402
import test_prolog_vm_compiler  # noqa: E402
import test_prolog_vm_runtime  # noqa: E402
import test_prolog_vm_stress  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all prolog-vm-compiler tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_prolog_vm_capabilities,
        test_prolog_vm_compiler,
        test_prolog_vm_runtime,
        test_prolog_vm_cli,
        test_prolog_vm_stress,
        test_prolog_bytecode_vm_stress,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
