"""Unified TAP v14 test runner for ``music-analysis``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_coverage_branches  # noqa: E402
import test_features  # noqa: E402
import test_frequency  # noqa: E402
import test_harmonic  # noqa: E402
import test_hostile_inputs  # noqa: E402
import test_onset  # noqa: E402
import test_pbt  # noqa: E402
import test_pitch  # noqa: E402
import test_transcription  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all music-analysis tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_coverage_branches,
        test_features,
        test_frequency,
        test_harmonic,
        test_hostile_inputs,
        test_onset,
        test_pbt,
        test_pitch,
        test_transcription,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
