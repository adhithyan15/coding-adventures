"""Tests for the selector that schedules the reader-observer CI lane."""

from __future__ import annotations

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from reader_observer_ci_selector import (
    PlanError,
    should_run_for_file,
    should_run_for_plan,
)

SCRIPT = Path(__file__).with_name("reader_observer_ci_selector.py")


def plan(
    *, affected: object, force: object = False, schema_version: object = 1
) -> dict:
    """Build the smallest selection-shaped plan, including invalid values."""
    return {
        "schema_version": schema_version,
        "force": force,
        "affected_packages": affected,
    }


class ReaderObserverCiSelectorTests(unittest.TestCase):
    def test_missing_plan_conservatively_selects_tests(self) -> None:
        with tempfile.TemporaryDirectory() as temporary_directory:
            missing = Path(temporary_directory) / "missing-build-plan.json"
            self.assertTrue(should_run_for_file(missing))

    def test_null_affected_packages_selects_full_build_tests(self) -> None:
        self.assertTrue(should_run_for_plan(plan(affected=None)))

    def test_empty_affected_packages_skips_package_tests(self) -> None:
        self.assertFalse(should_run_for_plan(plan(affected=[])))

    def test_included_package_selects_tests(self) -> None:
        self.assertTrue(should_run_for_plan(plan(affected=["rust/lean-kernel"])))

    def test_excluded_package_skips_tests(self) -> None:
        self.assertFalse(should_run_for_plan(plan(affected=["rust/pif-check"])))

    def test_force_selects_tests_even_with_empty_affected_list(self) -> None:
        self.assertTrue(should_run_for_plan(plan(affected=[], force=True)))

    def test_wrong_schema_version_is_rejected(self) -> None:
        with self.assertRaisesRegex(PlanError, "schema_version"):
            should_run_for_plan(plan(affected=[], schema_version=2))

    def test_wrong_force_type_is_rejected(self) -> None:
        with self.assertRaisesRegex(PlanError, "force"):
            should_run_for_plan(plan(affected=[], force="false"))

    def test_wrong_affected_package_shape_is_rejected(self) -> None:
        for affected in ("rust/lean-kernel", ["rust/lean-kernel", 7]):
            with (
                self.subTest(affected=affected),
                self.assertRaisesRegex(PlanError, "affected_packages"),
            ):
                should_run_for_plan(plan(affected=affected))

    def test_missing_affected_packages_is_rejected(self) -> None:
        with self.assertRaisesRegex(PlanError, "affected_packages"):
            should_run_for_plan({"schema_version": 1, "force": False})

    def test_duplicate_json_fields_are_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as temporary_directory:
            path = Path(temporary_directory) / "build-plan.json"
            path.write_text(
                '{"schema_version":1,"schema_version":1,"force":false,'
                '"affected_packages":[]}',
                encoding="utf-8",
            )
            with self.assertRaisesRegex(PlanError, "duplicate"):
                should_run_for_file(path)

    def test_cli_emits_only_boolean_tokens(self) -> None:
        with tempfile.TemporaryDirectory() as temporary_directory:
            path = Path(temporary_directory) / "build-plan.json"
            path.write_text(json.dumps(plan(affected=[])), encoding="utf-8")
            result = subprocess.run(
                [sys.executable, str(SCRIPT), str(path)],
                check=False,
                capture_output=True,
                text=True,
            )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, "false\n")
        self.assertEqual(result.stderr, "")

    def test_cli_fails_closed_on_malformed_json(self) -> None:
        with tempfile.TemporaryDirectory() as temporary_directory:
            path = Path(temporary_directory) / "build-plan.json"
            path.write_text("{broken", encoding="utf-8")
            result = subprocess.run(
                [sys.executable, str(SCRIPT), str(path)],
                check=False,
                capture_output=True,
                text=True,
            )
        self.assertEqual(result.returncode, 2)
        self.assertEqual(result.stdout, "")
        self.assertIn("build-plan error", result.stderr)

    def test_cli_rejects_non_json_numeric_constants_in_ignored_fields(self) -> None:
        with tempfile.TemporaryDirectory() as temporary_directory:
            path = Path(temporary_directory) / "build-plan.json"
            for constant in ("NaN", "Infinity", "-Infinity"):
                with self.subTest(constant=constant):
                    path.write_text(
                        '{"schema_version":1,"force":false,'
                        f'"affected_packages":[],"unused":{constant}'
                        "}",
                        encoding="utf-8",
                    )
                    result = subprocess.run(
                        [sys.executable, str(SCRIPT), str(path)],
                        check=False,
                        capture_output=True,
                        text=True,
                    )
                    self.assertEqual(result.returncode, 2)
                    self.assertEqual(result.stdout, "")
                    self.assertIn("non-JSON numeric constant", result.stderr)


if __name__ == "__main__":
    unittest.main()
