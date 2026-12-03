"""Unified TAP v14 test runner for coding-adventures-audio-device-sink."""

from __future__ import annotations

from coding_adventures_test_bootstrap import Suite, run_main
from test_audio_device_sink import register_tests as register_unit
from test_hostile_inputs import register_tests as register_hostile
from test_pbt import register_tests as register_pbt


def build_suite() -> Suite:
    """Collect all audio-device-sink tests into a single deterministic Suite."""
    suite = Suite()
    register_unit(suite)
    register_hostile(suite)
    register_pbt(suite)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
