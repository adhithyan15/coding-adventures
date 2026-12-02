"""Combined TAP v14 test runner for daw-envelope-lfo."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main


def main() -> int:
    """Execute all daw-envelope-lfo test suites."""
    tests_dir = str(Path(__file__).resolve().parent)
    if tests_dir not in sys.path:
        sys.path.insert(0, tests_dir)

    import test_daw_envelope_lfo
    import test_hostile_inputs
    import test_pbt

    suite = Suite()
    test_daw_envelope_lfo.register_tests(suite)
    test_hostile_inputs.register_tests(suite)
    test_pbt.register_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
