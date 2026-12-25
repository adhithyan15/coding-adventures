"""Combined TAP v14 runner for conduit."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_application  # noqa: E402
import test_halt_exception  # noqa: E402
import test_handler_context  # noqa: E402
import test_request  # noqa: E402
import test_server_dispatch  # noqa: E402
import test_server_e2e  # noqa: E402
from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402


def main() -> int:
    """Execute every conduit test module in one deterministic suite."""
    suite = Suite()
    test_application.register_tests(suite)
    test_halt_exception.register_tests(suite)
    test_handler_context.register_tests(suite)
    test_request.register_tests(suite)
    test_server_dispatch.register_tests(suite)
    test_server_e2e.register_tests(suite)
    try:
        return run_main(suite)
    finally:
        test_server_e2e.shutdown()


if __name__ == "__main__":
    raise SystemExit(main())
