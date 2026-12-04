"""Unified TAP v14 test runner for ``vendor-api-simulators``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_cross_api  # noqa: E402
import test_cuda  # noqa: E402
import test_metal  # noqa: E402
import test_opencl  # noqa: E402
import test_opengl  # noqa: E402
import test_vulkan  # noqa: E402
import test_webgpu  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all vendor_api_simulators tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_cross_api,
        test_cuda,
        test_metal,
        test_opencl,
        test_opengl,
        test_vulkan,
        test_webgpu,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
