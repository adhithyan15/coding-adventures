"""Unified TAP v14 test runner for ``wav-sink``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_capabilities  # noqa: E402
import test_hostile_inputs  # noqa: E402
import test_pbt  # noqa: E402
import test_wav_sink  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all wav-sink tests into one deterministic Suite."""
    suite = Suite()
    for mod in (test_capabilities, test_hostile_inputs, test_pbt, test_wav_sink):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
