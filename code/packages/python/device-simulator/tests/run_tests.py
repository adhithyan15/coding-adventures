"""Combined TAP v14 test runner for device-simulator."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_amd_gpu import register_tests as register_amd_gpu_tests  # noqa: E402
from test_apple_ane import register_tests as register_apple_ane_tests  # noqa: E402
from test_cross_device import (  # noqa: E402
    register_tests as register_cross_device_tests,
)
from test_global_memory import (  # noqa: E402
    register_tests as register_global_memory_tests,
)
from test_google_tpu import register_tests as register_google_tpu_tests  # noqa: E402
from test_intel_gpu import register_tests as register_intel_gpu_tests  # noqa: E402
from test_nvidia_gpu import register_tests as register_nvidia_gpu_tests  # noqa: E402
from test_work_distributor import (  # noqa: E402
    register_tests as register_work_distributor_tests,
)


def main() -> int:
    """Execute all device-simulator test suites."""
    suite = Suite()
    register_amd_gpu_tests(suite)
    register_apple_ane_tests(suite)
    register_cross_device_tests(suite)
    register_global_memory_tests(suite)
    register_google_tpu_tests(suite)
    register_intel_gpu_tests(suite)
    register_nvidia_gpu_tests(suite)
    register_work_distributor_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
