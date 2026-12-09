"""Unified TAP v14 test runner for ``dsp-wavelets``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_cwt  # noqa: E402
import test_dwt  # noqa: E402
import test_hostile_inputs  # noqa: E402
import test_pbt  # noqa: E402
import test_swt  # noqa: E402
import test_two_d  # noqa: E402
import test_wavedec  # noqa: E402
import test_wavelet  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all dsp-wavelets tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_cwt,
        test_dwt,
        test_hostile_inputs,
        test_pbt,
        test_swt,
        test_two_d,
        test_wavedec,
        test_wavelet,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
