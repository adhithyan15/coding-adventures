from __future__ import annotations

import os
import shutil
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]
WORKFLOW = SCRIPTS.parents[1] / ".github/workflows/ci.yml"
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
        scripts = self.root / "code/scripts"
        scripts.mkdir(parents=True)
        shutil.copyfile(SCRIPTS / "vos_results_guard.py", scripts / "vos_results_guard.py")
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

    def run_workflow_selector(self, event: str, daily: str, forced: str) -> str:
        step = WORKFLOW.read_text(encoding="utf-8").split(
            "      - name: Select metadata contracts\n", 1
        )[1].split("\n      - name:", 1)[0]
        shell = textwrap.dedent(step.split("        run: |\n", 1)[1])
        output = self.root / "github-output"
        output.unlink(missing_ok=True)
        subprocess.run(
            ["bash", "-euo", "pipefail", "-c", shell],
            cwd=self.root,
            check=True,
            env={
                **os.environ,
                "DAILY": daily,
                "FORCED": forced,
                "DIFF_BASE": self.base,
                "PR_BASE_SHA": self.base,
                "PR_HEAD_SHA": self.git("rev-parse", "HEAD"),
                "TREE_REV": self.git("rev-parse", "HEAD"),
                "EVENT_NAME": event,
                "GITHUB_OUTPUT": str(output),
            },
        )
        return output.read_text(encoding="utf-8")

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
        scripts.mkdir(exist_ok=True)
        for name in ("metadata_contract_scope.py", "benchmark_content_guard.py"):
            shutil.copyfile(SCRIPTS / name, scripts / name)
        (scripts / "benchmark_banned_shingles.txt").touch()
        command = [
            sys.executable, str(scripts / "metadata_contract_scope.py"),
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

    def test_prose_only_fast_path_keeps_required_rollup_for_vos_history_failure(self) -> None:
        # The final tree is prose-only, while the first-parent history contains
        # a non-spec commit after a results-file change. The VOS guard must force
        # the contracts rollup to run so its unchanged full command can fail.
        results = self.write(
            "code/specs/data/vos30-capacity-results.json", '{"version": 1}\n'
        )
        self.commit()
        results.write_text('{"version": 2}\n', encoding="utf-8")
        self.git("add", "code/specs/data/vos30-capacity-results.json")
        self.git("commit", "-qm", "Record capacity results")
        self.write("README.md", "temporary out-of-spec history\n")
        self.git("add", "README.md")
        self.git("commit", "-qm", "Add temporary path")
        (self.root / "README.md").unlink()
        results.write_text('{"version": 1}\n', encoding="utf-8")
        self.spec.write_text("# Warrant with prose changes\n", encoding="utf-8")
        self.git("add", "-A")
        self.git("commit", "-qm", "Restore tree and edit prose")

        output = self.run_workflow_selector("pull_request", "false", "false")
        self.assertTrue(output.endswith("required=true\n"), output)
        result = subprocess.run(
            [
                sys.executable,
                str(self.root / "code/scripts/vos_results_guard.py"),
                "--base", self.base,
                "--head", self.git("rev-parse", "HEAD"),
                "--tree-rev", self.git("rev-parse", "HEAD"),
            ],
            cwd=self.root, capture_output=True, text=True, check=False,
        )
        self.assertEqual(result.returncode, 1, result.stderr)

    def test_workflow_never_runs_the_candidate_selector_when_it_changes(self) -> None:
        self.write("code/scripts/metadata_contract_scope.py", 'print("required=false")')
        self.commit()
        output = self.run_workflow_selector("pull_request", "false", "false")
        self.assertIn("required=true\n", output)
        self.assertNotIn("required=false\n", output)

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
        cases = (
            ("schedule", "true", "true", "true"),
            ("schedule", "false", "true", "false"),
            ("workflow_dispatch", "false", "false", "true"),
            ("pull_request", "false", "true", "true"),
        )
        for event, daily, forced, expected in cases:
            with self.subTest(event=event, daily=daily, forced=forced):
                self.assertEqual(
                    self.run_workflow_selector(event, daily, forced),
                    f"required={expected}\n",
                )

    def test_workflow_uses_the_scope_output_and_checks_result(self) -> None:
        workflow = WORKFLOW.read_text(encoding="utf-8")
        for binding in (
            "contracts_required: ${{ steps.metadata-scope.outputs.required }}",
            "BENCHMARK_CONTENT_DIFF_BASE: ${{ needs.detect.outputs.metadata_diff_base }}",
            "metadata_contracts_result: ${{ steps.metadata-contracts.outcome }}",
            "METADATA_CONTRACTS_RESULT: ${{ needs.contracts.outputs.metadata_contracts_result || 'skipped' }}",
            "if: needs.detect.outputs.contracts_required == 'true'",
            "DAILY: ${{ steps.detect-main.outputs.cross_os_full }}",
            'PR_BASE_SHA: ${{ github.event.pull_request.base.sha }}',
            "CONTRACTS_REQUIRED: ${{ needs.detect.outputs.contracts_required }}",
            (
                'case "$CONTRACTS_REQUIRED:$METADATA_CONTRACTS_RESULT" in\n'
                "            true:success|false:skipped) ;;"
            ),
        ):
            self.assertIn(binding, workflow)


if __name__ == "__main__":
    unittest.main()
