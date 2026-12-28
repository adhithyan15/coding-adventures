"""The package's test adapter must never report a skipped test as passed."""

from __future__ import annotations

import io
import types
import unittest

from _harness import register_module
from coding_adventures_test_bootstrap import Suite


def _module_of(*cases: type) -> types.ModuleType:
    """A throwaway test module holding ``cases``."""
    mod = types.ModuleType("fake_tests")
    for case in cases:
        case.__module__ = mod.__name__
        mod.__dict__[case.__name__] = case
    return mod


class SkipReportingTests(unittest.TestCase):
    def test_decorated_skips_are_returned_not_run(self) -> None:
        @unittest.skip("whole class")
        class Gone(unittest.TestCase):
            def test_a(self) -> None:
                raise AssertionError("must not run")

        class Partly(unittest.TestCase):
            @unittest.skipIf(True, "one method")
            def test_b(self) -> None:
                raise AssertionError("must not run")

            def test_c(self) -> None:
                pass

        suite = Suite()
        skipped = register_module(suite, _module_of(Gone, Partly))
        self.assertEqual(
            sorted(skipped),
            [
                ("fake_tests/Gone.test_a", "whole class"),
                ("fake_tests/Partly.test_b", "one method"),
            ],
        )
        out = io.StringIO()
        summary = suite.run(out=out)
        self.assertEqual((summary.total, summary.passed), (1, 1))
        self.assertNotIn("test_a", out.getvalue())

    def test_skip_while_running_is_a_failure(self) -> None:
        class Late(unittest.TestCase):
            def test_d(self) -> None:
                self.skipTest("decided too late")

        suite = Suite()
        self.assertEqual(register_module(suite, _module_of(Late)), [])
        summary = suite.run(out=io.StringIO())
        self.assertEqual((summary.passed, summary.failed), (0, 1))
