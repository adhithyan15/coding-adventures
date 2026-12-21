"""Combined TAP v14 runner for synth-physical-granular."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_hostile_inputs  # noqa: E402
import test_pbt  # noqa: E402
import test_synth_physical_granular  # noqa: E402
from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402


def main() -> int:
    """Execute every synth-physical-granular test module in one deterministic suite."""
    suite = Suite()
    test_hostile_inputs.register_tests(suite)
    test_pbt.register_tests(suite)
    test_synth_physical_granular.register_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
