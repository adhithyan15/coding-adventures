"""Combined TAP v14 test runner for chacha20-poly1305."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_chacha20_poly1305 import (  # noqa: E402
    register_tests as register_chacha20_poly1305_tests,
)
from test_se04_shared_fixture import (  # noqa: E402
    register_tests as register_se04_shared_fixture_tests,
)


def main() -> int:
    """Execute all chacha20-poly1305 test suites."""
    suite = Suite()
    register_chacha20_poly1305_tests(suite)
    register_se04_shared_fixture_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
