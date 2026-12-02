"""CommonMark 0.31.2 Specification Compliance Tests.

This file runs all 652 examples from the CommonMark 0.31.2 specification,
comparing our parser + HTML renderer output against the expected HTML.

The spec JSON is downloaded from https://spec.commonmark.org/0.31.2/spec.json
and stored locally at tests/spec.json.

=== Why 652 tests? ===

The CommonMark 0.31.2 spec has exactly 652 numbered examples covering:
  - Tabs and whitespace handling
  - ATX and setext headings
  - Thematic breaks
  - Fenced and indented code blocks
  - HTML blocks (7 types)
  - Blockquotes
  - Lists (ordered, unordered, tight, loose)
  - Inline: code spans, emphasis, links, images, autolinks, HTML, backslash escapes
  - Precedence rules
  - Edge cases

Passing all 652 examples means the parser is 100% CommonMark 0.31.2 compliant.
"""

import json
import os
import re

from _harness import wrap_test
from coding_adventures_document_ast_to_html import to_html
from coding_adventures_test_bootstrap import Suite, run_main

from coding_adventures_commonmark_parser import parse

# Load the spec from the local JSON file.
# The file is committed alongside this test — no network access needed.
_SPEC_PATH = os.path.join(os.path.dirname(__file__), "spec.json")

with open(_SPEC_PATH, encoding="utf-8") as f:
    _SPEC_EXAMPLES = json.load(f)

# Total expected: 652 examples
assert len(_SPEC_EXAMPLES) == 652, f"Expected 652 examples, got {len(_SPEC_EXAMPLES)}"


def _run_example(example: dict) -> tuple[str, str]:
    """Run a spec example and return (actual_html, expected_html)."""
    markdown = example["markdown"]
    expected_html = example["html"]
    document = parse(markdown)
    actual_html = to_html(document)
    return actual_html, expected_html


def test_commonmark_spec_example(example: dict) -> None:
    """Run a single CommonMark spec example.

    For each example, we parse the Markdown, render to HTML, and compare
    the output to the expected HTML from the spec.

    On failure, the test message includes the example number and section
    to make it easy to look up in the spec.
    """
    actual, expected = _run_example(example)

    assert actual == expected, (
        f"CommonMark spec example {example['example']} failed "
        f"(section: {example['section']}, "
        f"line {example['start_line']}–{example['end_line']}).\n\n"
        f"Markdown:\n{example['markdown']!r}\n\n"
        f"Expected:\n{expected!r}\n\n"
        f"Got:\n{actual!r}"
    )


def _sanitize_section(section: str) -> str:
    return re.sub(r"[^A-Za-z0-9._-]+", "_", section).strip("_") or "section"


def register_tests(suite: Suite) -> None:
    """Register all 652 CommonMark spec example tests into ``suite``."""
    for example in _SPEC_EXAMPLES:
        test_id = f"spec/example_{example['example']}_{_sanitize_section(example['section'])}"

        def _run_case(ex: dict = example) -> None:
            test_commonmark_spec_example(ex)

        suite.add(test_id, wrap_test(_run_case))


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
