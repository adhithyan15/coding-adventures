"""Unified TAP v14 test runner for ``fpga``.

Runs every test module on the zero-dependency ``coding_adventures_test_bootstrap``
harness.  ``register_namespace`` collects the plain ``test_*`` functions and the
``Test*`` classes (fresh instance per test, ``setup_method``/``teardown_method``
honoured) of each module.  Usage::

    PYTHONPATH="src:../test-bootstrap/src:..." python3 tests/run_tests.py [--seed N]
"""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, register_namespace, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_bitstream  # noqa: E402
import test_clb  # noqa: E402
import test_examples  # noqa: E402
import test_fabric  # noqa: E402
import test_io_block  # noqa: E402
import test_lut  # noqa: E402
import test_slice  # noqa: E402
import test_switch_matrix  # noqa: E402

_MODULES = (
    test_bitstream,
    test_clb,
    test_examples,
    test_fabric,
    test_io_block,
    test_lut,
    test_slice,
    test_switch_matrix,
)


def build_suite() -> Suite:
    """Collect every test of the package into one deterministic ``Suite``."""
    suite = Suite()
    for mod in _MODULES:
        register_namespace(suite, mod.__name__, vars(mod))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
