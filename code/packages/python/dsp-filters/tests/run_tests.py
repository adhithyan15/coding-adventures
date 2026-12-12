"""Combined TAP v14 test runner for dsp-filters."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_biquad_sos import register_tests as register_biquad_sos  # noqa: E402
from test_checked_biquad import register_tests as register_checked_biquad  # noqa: E402
from test_checked_properties import (  # noqa: E402
    register_tests as register_checked_properties,
)
from test_design import register_tests as register_design  # noqa: E402
from test_designer_normalization import (  # noqa: E402
    register_tests as register_designer_normalization,
)
from test_fir import register_tests as register_fir  # noqa: E402
from test_hostile_inputs import register_tests as register_hostile_inputs  # noqa: E402
from test_iir import register_tests as register_iir  # noqa: E402
from test_pbt import register_tests as register_pbt  # noqa: E402
from test_shared_conformance import (  # noqa: E402
    register_tests as register_shared_conformance,
)


def main() -> int:
    """Execute all dsp-filters test suites."""
    suite = Suite()
    register_biquad_sos(suite)
    register_checked_biquad(suite)
    register_checked_properties(suite)
    register_design(suite)
    register_designer_normalization(suite)
    register_fir(suite)
    register_hostile_inputs(suite)
    register_iir(suite)
    register_pbt(suite)
    register_shared_conformance(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
