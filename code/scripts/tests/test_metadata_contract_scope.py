from __future__ import annotations

import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))

import benchmark_content_guard as guard
import metadata_contract_scope as scope


class MetadataContractScopeTests(unittest.TestCase):
    def setUp(self) -> None:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.git("init", "-q")
        self.git("config", "user.name", "Metadata contract test")
        self.git("config", "user.email", "metadata@example.invalid")
        self.spec = self.write(
            "code/specs/VER04za-warrant-generated-parsers.md", "# Warrant\n"
        )
        self.catalogue = self.write(
            "code/specs/VER13-assumption-catalogue.md", "# Assumptions\n"
        )
        self.base = self.commit()

    def git(self, *args: str) -> str:
        return subprocess.check_output(["git", *args], cwd=self.root, text=True).strip()

    def write(self, path: str, text: str) -> Path:
        file = self.root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text, encoding="utf-8")
        return file

    def commit(self) -> str:
        self.git("add", "-A")
        self.git("commit", "-qm", "Fixture")
        return self.git("rev-parse", "HEAD")

    def test_plain_spec_modification_gets_the_incremental_content_guard(self) -> None:
        # Build the marker from pieces to keep this test source free of a full ID.
        marker = "a1b2c3d4" + "e5f6a7b8" + "c9d0e1f2"
        self.spec.write_text(f"Benchmark question {marker}\n", encoding="utf-8")
        self.commit()
        selected = scope.prose_changes(self.base, self.root)
        self.assertEqual(selected, [self.spec])
        self.assertTrue(guard.scan_files([self.spec], self.root, {}))

    def test_addition_of_a_plain_spec_uses_the_same_content_guard(self) -> None:
        added = self.write("code/specs/ABC99-new-spec.md", "# New spec\n")
        self.commit()
        self.assertEqual(scope.prose_changes(self.base, self.root), [added])

    def test_cli_skips_only_after_the_changed_prose_passes_the_guard(self) -> None:
        scripts = self.root / "code/scripts"
        scripts.mkdir()
        for name in ("metadata_contract_scope.py", "benchmark_content_guard.py"):
            shutil.copyfile(SCRIPTS / name, scripts / name)
        (scripts / "benchmark_banned_shingles.txt").touch()
        command = [
            sys.executable, str(scripts / "metadata_contract_scope.py"),
            "--event", "pull_request", "--daily", "false", "--forced", "false",
            "--base", self.base,
        ]

        # These files stand in for the harness installed by the workflow.
        # Commit only the document to keep the fixture's Git range prose-only.
        self.spec.write_text("# Warrant with more detail\n", encoding="utf-8")
        self.git("commit", "-qam", "Prose edit")
        result = subprocess.run(command, capture_output=True, text=True, check=False)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.strip(), "required=false")

        marker = "a1b2c3d4" + "e5f6a7b8" + "c9d0e1f2"
        self.spec.write_text(f"Benchmark question {marker}\n", encoding="utf-8")
        self.git("commit", "-qam", "Prose containing a benchmark ID")
        result = subprocess.run(command, capture_output=True, text=True, check=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("unpublishable benchmark content", result.stderr)
        self.assertEqual(result.stdout, "")

    def test_benchmark_scan_follows_changed_code_on_package_prs(self) -> None:
        added = self.write("code/packages/python/demo/example.py", "pass\n")
        self.write("README.md", "# Outside the content guard\n")
        self.spec.unlink()
        self.commit()
        self.assertEqual(guard.changed_repository_files(self.base, self.root), [added])

    def test_benchmark_policy_edit_requires_a_full_scan(self) -> None:
        self.write("code/scripts/benchmark_guard_allowlist.txt", "")
        self.commit()
        self.assertIsNone(guard.changed_repository_files(self.base, self.root))

    def test_benchmark_scan_accounts_for_unchanged_links(self) -> None:
        target = self.write("benchmark-text.txt", "initial\n")
        link = self.spec.with_name("linked.md")
        link.symlink_to("../../benchmark-text.txt")
        base = self.commit()
        target.write_text("changed\n", encoding="utf-8")
        self.commit()
        self.assertIsNone(guard.changed_repository_files(base, self.root))

    def test_protected_spec_or_non_prose_input_requires_metadata(self) -> None:
        self.catalogue.write_text("# Changed machine input\n", encoding="utf-8")
        self.commit()
        self.assertIsNone(scope.prose_changes(self.base, self.root))
        base = self.git("rev-parse", "HEAD")
        self.write(".github/workflows/ci.yml", "name: CI\n")
        self.commit()
        self.assertIsNone(scope.prose_changes(base, self.root))

    def test_spec_rename_or_type_change_requires_metadata(self) -> None:
        renamed = self.spec.with_stem("renamed")
        self.spec.rename(renamed)
        base = self.commit()
        self.assertIsNone(scope.prose_changes(self.base, self.root))
        renamed.unlink()
        renamed.symlink_to(self.catalogue.name)
        self.commit()
        self.assertIsNone(scope.prose_changes(base, self.root))

    def test_missing_or_empty_diff_requires_metadata(self) -> None:
        self.assertIsNone(scope.prose_changes("HEAD", self.root))
        self.assertIsNone(scope.prose_changes(self.base, self.root))

    def test_daily_schedule_and_manual_full_builds_require_reconciliation(self) -> None:
        self.assertTrue(scope.select("schedule", daily=True, forced=True, base=""))
        self.assertFalse(scope.select("schedule", daily=False, forced=True, base=""))
        self.assertTrue(scope.select("workflow_dispatch", daily=False, forced=False, base=""))
        self.assertTrue(scope.select("pull_request", daily=False, forced=True, base=""))

    def test_workflow_uses_the_scope_output_and_checks_result(self) -> None:
        workflow = (SCRIPTS.parents[1] / ".github/workflows/ci.yml").read_text(
            encoding="utf-8"
        )
        for binding in (
            "contracts_required: ${{ steps.metadata-scope.outputs.required }}",
            "BENCHMARK_CONTENT_DIFF_BASE: ${{ needs.detect.outputs.metadata_diff_base }}",
            "DAILY: ${{ steps.detect-main.outputs.cross_os_full }}",
            'PR_BASE_SHA: ${{ github.event.pull_request.base.sha }}',
            "CONTRACTS_REQUIRED: ${{ needs.detect.outputs.contracts_required }}",
            (
                'case "$CONTRACTS_REQUIRED:$CONTRACTS_RESULT" in\n'
                "            true:success|false:skipped) ;;"
            ),
        ):
            self.assertIn(binding, workflow)


if __name__ == "__main__":
    unittest.main()
