"""Combined TAP v14 test runner for image_codec_png."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_png import register_tests as register_png_tests  # noqa: E402
from test_portable_conformance import (  # noqa: E402
    register_tests as register_portable_tests,
)


def main() -> int:
    """Execute all image_codec_png test suites."""
    suite = Suite()
    register_png_tests(suite)
    register_portable_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
