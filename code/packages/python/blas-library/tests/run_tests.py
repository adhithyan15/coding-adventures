"""Unified TAP v14 test runner for ``blas-library``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_cpu_blas  # noqa: E402
import test_cross_backend  # noqa: E402
import test_cuda_blas  # noqa: E402
import test_metal_blas  # noqa: E402
import test_ml_extensions  # noqa: E402
import test_opencl_blas  # noqa: E402
import test_opengl_blas  # noqa: E402
import test_registry  # noqa: E402
import test_types  # noqa: E402
import test_vulkan_blas  # noqa: E402
import test_webgpu_blas  # noqa: E402


def build_suite() -> Suite:
    """Collect all BLAS library unit and cross-backend tests into one Suite."""
    suite = Suite()
    for mod in (
        test_types,
        test_registry,
        test_cpu_blas,
        test_cuda_blas,
        test_opencl_blas,
        test_metal_blas,
        test_vulkan_blas,
        test_webgpu_blas,
        test_opengl_blas,
        test_ml_extensions,
        test_cross_backend,
    ):
        mod.register(suite)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
