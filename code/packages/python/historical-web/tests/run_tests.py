"""Unified TAP v14 test runner for ``historical-web``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_assurance  # noqa: E402
import test_html2_decimal_references_1995_assurance  # noqa: E402
import test_html2_document_shell_1995_assurance  # noqa: E402
import test_html2_lists_1995_assurance  # noqa: E402
import test_html2_paragraphs_assurance  # noqa: E402
import test_http10_content_length_assurance  # noqa: E402
import test_http10_header_block_assurance  # noqa: E402
import test_http10_header_field_line_assurance  # noqa: E402
import test_http10_request_head_assurance  # noqa: E402
import test_http10_request_line_assurance  # noqa: E402
import test_http10_response_head_assurance  # noqa: E402
import test_http10_status_line_assurance  # noqa: E402
import test_profiles  # noqa: E402
import test_scanner_boundaries  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all historical-web tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_assurance,
        test_html2_decimal_references_1995_assurance,
        test_html2_document_shell_1995_assurance,
        test_html2_lists_1995_assurance,
        test_html2_paragraphs_assurance,
        test_http10_content_length_assurance,
        test_http10_header_block_assurance,
        test_http10_header_field_line_assurance,
        test_http10_request_head_assurance,
        test_http10_request_line_assurance,
        test_http10_response_head_assurance,
        test_http10_status_line_assurance,
        test_profiles,
        test_scanner_boundaries,
    ):
        register_module(suite, mod)
        reg_param = getattr(mod, "register_parametrized", None)
        if callable(reg_param):
            reg_param(suite)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
