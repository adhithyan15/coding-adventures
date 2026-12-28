"""Unified TAP v14 test runner for ``ml-framework-core``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_autograd  # noqa: E402
import test_device  # noqa: E402
import test_end_to_end_training  # noqa: E402
import test_functions  # noqa: E402
import test_harness  # noqa: E402
import test_integration  # noqa: E402
import test_numpy_interop  # noqa: E402
import test_numpy_interop_no_numpy  # noqa: E402
import test_parameter  # noqa: E402
import test_rust_backend_dispatch  # noqa: E402
import test_rust_backend_fallback  # noqa: E402
import test_rust_backend_parity  # noqa: E402
import test_tensor  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> tuple[Suite, list[tuple[str, str]]]:
    """Collect all ml-framework-core tests into one deterministic Suite.

    Also returns the tests that were skipped, so they can be reported.
    """
    suite = Suite()
    skipped: list[tuple[str, str]] = []
    for mod in (
        test_autograd,
        test_device,
        test_end_to_end_training,
        test_functions,
        test_harness,
        test_integration,
        test_numpy_interop,
        test_numpy_interop_no_numpy,
        test_parameter,
        test_rust_backend_dispatch,
        test_rust_backend_fallback,
        test_rust_backend_parity,
        test_tensor,
    ):
        skipped.extend(register_module(suite, mod))
    return suite, skipped


def main() -> int:
    """Run the suite, then say plainly what did not run."""
    suite, skipped = build_suite()
    status = run_main(suite)
    for test_id, reason in sorted(skipped):
        print(f"# SKIP {test_id}: {reason}")
    print(f"# skipped: {len(skipped)} (not run, and not counted as ok)")
    return status


if __name__ == "__main__":
    raise SystemExit(main())
