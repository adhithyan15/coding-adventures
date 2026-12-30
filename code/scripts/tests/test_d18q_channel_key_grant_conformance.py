from __future__ import annotations

import copy
import os
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "code" / "scripts"))

import validate_d18q_channel_key_grant_conformance as conformance  # noqa: E402


class D18QChannelKeyGrantConformanceTests(unittest.TestCase):
    def setUp(self) -> None:
        _, self.manifest = conformance.load_manifest()

    def test_repository_contract_is_complete(self) -> None:
        document = conformance.validate_repository()
        self.assertEqual(
            "D18Q-channel-key-grant-fixtures-v1", document["fixture_format"]
        )
        self.assertEqual(
            conformance.EXPECTED_LANE_IDS,
            {lane.lane_id for lane in conformance.LANES},
        )

    def test_lane_roster_rejects_missing_duplicate_and_reused_paths(self) -> None:
        with self.assertRaisesRegex(
            conformance.D18QConformanceError, "exactly the supported six"
        ):
            conformance.validate_lane_roster(conformance.LANES[:-1])
        duplicated = conformance.LANES[:-1] + (conformance.LANES[0],)
        with self.assertRaisesRegex(
            conformance.D18QConformanceError, "exactly the supported six"
        ):
            conformance.validate_lane_roster(duplicated)
        reused = conformance.LANES[:-1] + (
            conformance.Lane(
                "elixir",
                conformance.LANES[0].package_root,
                conformance.LANES[0].consumer_test,
            ),
        )
        with self.assertRaisesRegex(
            conformance.D18QConformanceError, "paths must be unique"
        ):
            conformance.validate_lane_roster(reused)

    def test_manifest_rejects_missing_case_and_transition_drift(self) -> None:
        changed = copy.deepcopy(self.manifest)
        changed["opening_negative_cases"] = changed["opening_negative_cases"][:-1]
        with self.assertRaisesRegex(
            conformance.D18QConformanceError, "opening negatives roster"
        ):
            conformance.validate_manifest(changed)

        changed = copy.deepcopy(self.manifest)
        changed["receiver_state_trace"]["steps"][4]["retained_epochs"] = ["3"]
        with self.assertRaisesRegex(
            conformance.D18QConformanceError, "transition trace"
        ):
            conformance.validate_manifest(changed)

    def test_manifest_rejects_secret_capability_and_error_drift(self) -> None:
        changed = copy.deepcopy(self.manifest)
        changed["secret_erasure_capabilities"][-1] = "unknown"
        with self.assertRaisesRegex(
            conformance.D18QConformanceError, "capability vocabulary"
        ):
            conformance.validate_manifest(changed)

        changed = copy.deepcopy(self.manifest)
        changed["stable_error_codes"][-1] = "unknown"
        with self.assertRaisesRegex(conformance.D18QConformanceError, "error roster"):
            conformance.validate_manifest(changed)

    def test_generator_blob_hash_matches_manifest(self) -> None:
        generator = conformance.GENERATOR_PATH.read_bytes()
        self.assertEqual(
            self.manifest["generator_blob_sha1"],
            conformance.git_blob_sha1(generator),
        )

    def test_build_lines_run_independently_from_the_package_root(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            package = root / "package"
            package.mkdir()
            (package / "BUILD").write_text(
                "cd ../dependency && install-tool\nrun-package-tests\n",
                encoding="utf-8",
            )
            lane = conformance.Lane("test", "package", "consumer")
            with mock.patch.object(conformance, "_run") as run:
                conformance.run_lane(lane, root)
            self.assertEqual(
                [
                    mock.call(
                        ["bash", "-c", "cd ../dependency && install-tool"],
                        package,
                        "D18Q test lane command 1/2",
                    ),
                    mock.call(
                        ["bash", "-c", "run-package-tests"],
                        package,
                        "D18Q test lane command 2/2",
                    ),
                ],
                run.call_args_list,
            )


    def run_d18_gate_verdict(
        self,
        fp_bundle_result: str,
        qt_bundle_result: str,
        selections: dict[str, str],
        outcomes: dict[str, str],
    ) -> subprocess.CompletedProcess[str]:
        workflow = (ROOT / ".github" / "workflows" / "ci.yml").read_text(
            encoding="utf-8"
        )
        start = workflow.index("          # Preserve each selected D18 verdict")
        end = workflow.index("          # The Kiln pilot always runs", start)
        gate_shell = textwrap.dedent(workflow[start:end])
        environment = os.environ.copy()
        environment["D18_FP_BUNDLE_RESULT"] = fp_bundle_result
        environment["D18_QT_BUNDLE_RESULT"] = qt_bundle_result
        for suite in ("D18F", "D18P", "D18Q", "D18T"):
            environment[f"{suite}_REQUIRED"] = selections.get(suite, "")
            environment[f"{suite}_RESULT"] = outcomes.get(suite, "")
        return subprocess.run(
            ["bash", "-c", f"set -euo pipefail\nfail=0\n{gate_shell}\nexit \"$fail\""],
            check=False,
            capture_output=True,
            env=environment,
            text=True,
        )

    def test_d18_gate_rejects_missing_selected_outcome(self) -> None:
        result = self.run_d18_gate_verdict(
            "success",
            "skipped",
            {"D18F": "true", "D18P": "false", "D18Q": "false", "D18T": "false"},
            {"D18P": "skipped", "D18Q": "skipped", "D18T": "skipped"},
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("D18F was selected but did not pass", result.stdout)

    def test_d18_gate_rejects_skipped_bundle_for_selected_suite(self) -> None:
        result = self.run_d18_gate_verdict(
            "skipped",
            "skipped",
            {"D18F": "true", "D18P": "false", "D18Q": "false", "D18T": "false"},
            {
                "D18F": "success",
                "D18P": "skipped",
                "D18Q": "skipped",
                "D18T": "skipped",
            },
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("D18F/P job result disagrees", result.stdout)

    def test_d18_gate_rejects_shared_setup_failure(self) -> None:
        result = self.run_d18_gate_verdict(
            "failure",
            "skipped",
            {"D18F": "true", "D18P": "true", "D18Q": "false", "D18T": "false"},
            {
                "D18F": "skipped",
                "D18P": "skipped",
                "D18Q": "skipped",
                "D18T": "skipped",
            },
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("D18F was selected but did not pass", result.stdout)
        self.assertIn("D18P was selected but did not pass", result.stdout)
        self.assertIn("D18F/P job result disagrees", result.stdout)

    def test_d18_gate_rejects_cancelled_bundle_and_suite(self) -> None:
        result = self.run_d18_gate_verdict(
            "cancelled",
            "skipped",
            {"D18F": "true", "D18P": "false", "D18Q": "false", "D18T": "false"},
            {
                "D18F": "cancelled",
                "D18P": "skipped",
                "D18Q": "skipped",
                "D18T": "skipped",
            },
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("D18F was selected but did not pass", result.stdout)
        self.assertIn("D18F/P job result disagrees", result.stdout)

    def test_d18_gate_accepts_selected_suite_success(self) -> None:
        result = self.run_d18_gate_verdict(
            "success",
            "skipped",
            {"D18F": "true", "D18P": "false", "D18Q": "false", "D18T": "false"},
            {
                "D18F": "success",
                "D18P": "skipped",
                "D18Q": "skipped",
                "D18T": "skipped",
            },
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_d18_gate_accepts_all_unselected_suites_as_skipped(self) -> None:
        result = self.run_d18_gate_verdict(
            "skipped",
            "skipped",
            {"D18F": "false", "D18P": "false", "D18Q": "false", "D18T": "false"},
            {
                "D18F": "skipped",
                "D18P": "skipped",
                "D18Q": "skipped",
                "D18T": "skipped",
            },
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_d18_qt_bundle_accepts_selected_suite_success(self) -> None:
        result = self.run_d18_gate_verdict(
            "skipped",
            "success",
            {"D18F": "false", "D18P": "false", "D18Q": "false", "D18T": "true"},
            {
                "D18F": "skipped",
                "D18P": "skipped",
                "D18Q": "skipped",
                "D18T": "success",
            },
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_ci_workflow_has_stable_job_and_aggregate_dependency(self) -> None:
        workflow = (ROOT / ".github" / "workflows" / "ci.yml").read_text(
            encoding="utf-8"
        )
        self.assertIn("d18-fp-conformance:", workflow)
        self.assertIn("d18-qt-conformance:", workflow)
        self.assertIn("D18Q channel-key grant conformance", workflow)
        self.assertIn("d18q_result: ${{ steps.d18q.outcome }}", workflow)
        self.assertIn(
            "needs['d18-qt-conformance'].outputs.d18q_result || 'skipped'",
            workflow,
        )
        self.assertIn(
            "D18_QT_BUNDLE_RESULT: ${{ needs['d18-qt-conformance'].result }}",
            workflow,
        )
        self.assertIn(
            "python3 code/scripts/validate_d18q_channel_key_grant_conformance.py",
            workflow,
        )
        self.assertIn("D18Q_RESULT:", workflow)
        gate = workflow[workflow.index("  ci-gate:"):]
        self.assertNotIn("actions/checkout", gate)
        self.assertIn("steps.shared_toolchains.outcome == 'success'", workflow)
        self.assertIn("!cancelled()", workflow)


if __name__ == "__main__":
    unittest.main()
