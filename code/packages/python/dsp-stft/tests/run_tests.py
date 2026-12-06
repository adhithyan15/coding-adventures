"""Combined TAP v14 test runner for dsp-stft."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_hostile_inputs import register_tests as register_hostile_inputs  # noqa: E402
from test_istft import register_tests as register_istft  # noqa: E402
from test_mel import register_tests as register_mel  # noqa: E402
from test_pbt import register_tests as register_pbt  # noqa: E402
from test_spectrogram import register_tests as register_spectrogram  # noqa: E402
from test_stft import register_tests as register_stft  # noqa: E402
from test_windows import register_tests as register_windows  # noqa: E402


def main() -> int:
    """Execute all dsp-stft test suites."""
    suite = Suite()
    register_hostile_inputs(suite)
    register_istft(suite)
    register_mel(suite)
    register_pbt(suite)
    register_spectrogram(suite)
    register_stft(suite)
    register_windows(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
