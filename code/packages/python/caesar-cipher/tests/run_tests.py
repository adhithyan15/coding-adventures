"""Combined TAP v14 test runner for caesar-cipher."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from _bootstrap_helpers import register_test_classes, wrap_test  # noqa: E402
from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_analysis import (  # noqa: E402
    TestBruteForce,
    TestEnglishFrequencies,
    TestFrequencyAnalysis,
)
from test_caesar_cipher import TestVersion  # noqa: E402
from test_cipher import (  # noqa: E402
    TestCasePreservation,
    TestClassicExample,
    TestEmptyString,
    TestFullAlphabet,
    TestNegativeShifts,
    TestNonAlphaPassthrough,
    TestRot13,
    TestRoundTrip,
    TestShiftWrapping,
)


def build_suite() -> Suite:
    """Register all caesar-cipher tests on a deterministic TAP v14 Suite."""
    suite = Suite()
    register_test_classes(
        suite,
        "test_analysis",
        TestEnglishFrequencies,
        TestBruteForce,
        TestFrequencyAnalysis,
    )
    register_test_classes(
        suite,
        "test_caesar_cipher",
        TestVersion,
    )
    register_test_classes(
        suite,
        "test_cipher",
        TestClassicExample,
        TestRoundTrip,
        TestCasePreservation,
        TestNonAlphaPassthrough,
        TestEmptyString,
        TestNegativeShifts,
        TestShiftWrapping,
        TestRot13,
        TestFullAlphabet,
    )
    for shift in range(26):

        def _round_trip_case(s: int = shift) -> None:
            TestRoundTrip().check_round_trip_shift(s)

        suite.add(
            f"test_cipher/TestRoundTrip.test_round_trip_all_shifts_{shift}",
            wrap_test(_round_trip_case),
        )
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
