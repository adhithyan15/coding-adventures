"""Combined TAP v14 test runner for dsp-fft."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_bluestein import register_tests as register_bluestein  # noqa: E402
from test_fft import register_tests as register_fft  # noqa: E402
from test_hostile_inputs import register_tests as register_hostile_inputs  # noqa: E402
from test_pbt import register_tests as register_pbt  # noqa: E402
from test_rfft import register_tests as register_rfft  # noqa: E402


def main() -> int:
    """Execute all dsp-fft test suites."""
    suite = Suite()
    register_bluestein(suite)
    register_fft(suite)
    register_hostile_inputs(suite)
    register_pbt(suite)
    register_rfft(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
