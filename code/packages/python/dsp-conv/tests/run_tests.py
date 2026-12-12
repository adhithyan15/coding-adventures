"""Combined TAP v14 test runner for dsp-conv."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_conv import register_tests as register_conv  # noqa: E402
from test_fft_conv import register_tests as register_fft_conv  # noqa: E402
from test_hostile_inputs import register_tests as register_hostile_inputs  # noqa: E402
from test_kernels import register_tests as register_kernels  # noqa: E402
from test_overlap_add import register_tests as register_overlap_add  # noqa: E402
from test_pbt import register_tests as register_pbt  # noqa: E402
from test_two_d import register_tests as register_two_d  # noqa: E402


def main() -> int:
    """Execute all dsp-conv test suites."""
    suite = Suite()
    register_conv(suite)
    register_fft_conv(suite)
    register_hostile_inputs(suite)
    register_kernels(suite)
    register_overlap_add(suite)
    register_pbt(suite)
    register_two_d(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
