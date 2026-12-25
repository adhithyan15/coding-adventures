"""Combined TAP v14 test runner for device-driver-framework."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_device import register_tests as register_device_tests  # noqa: E402
from test_registry import register_tests as register_registry_tests  # noqa: E402
from test_simulated_disk import (  # noqa: E402
    register_tests as register_simulated_disk_tests,
)
from test_simulated_display import (  # noqa: E402
    register_tests as register_simulated_display_tests,
)
from test_simulated_keyboard import (  # noqa: E402
    register_tests as register_simulated_keyboard_tests,
)
from test_simulated_nic import (  # noqa: E402
    register_tests as register_simulated_nic_tests,
)


def main() -> int:
    """Execute all device-driver-framework test suites."""
    suite = Suite()
    register_device_tests(suite)
    register_registry_tests(suite)
    register_simulated_disk_tests(suite)
    register_simulated_display_tests(suite)
    register_simulated_keyboard_tests(suite)
    register_simulated_nic_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
