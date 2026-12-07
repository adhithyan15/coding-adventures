from __future__ import annotations

import copy
import importlib
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[3]
SCRIPTS = ROOT / "code" / "scripts"
sys.path.insert(0, str(SCRIPTS))
retention = importlib.import_module("ci_ble_receipt_retention")


HEAD = "93c526d6cafe1327fe4aeef2f4aa2010a315492e"
ATTEMPT = "a" * 32
BASELINE_SHA = "1" * 64
MUTANT_SHA = "2" * 64


def write_json(path: Path, value: object) -> None:
    if path.name == "build-plan.json" and isinstance(value, dict):
        value = {
            "schema_version": 1,
            "force": False,
            "packages": [
                {"name": "go/example"},
                {"name": "rust/board-vm-bluetooth"},
            ],
            **value,
        }
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, sort_keys=True) + "\n", encoding="utf-8")


def control(label: str, marker: str, code: int, mutant: bool, digest: str) -> dict:
    return {
        "argv": [f"/receipt/executables/macos_no_radio-{label}", "--deadline-exit-control"],
        "cwd": f"/receipt/source-projections/{label}",
        "run_label": label,
        "executable_sha256_before_execution": digest,
        "child_environment": {"RUST_BACKTRACE": "0"},
        "mutant": mutant,
        "status": "completed",
        "returncode": code,
        "timed_out": False,
        "launch_error": None,
        "stdout": f"running {label}\n{marker}\n",
        "stderr": "",
        "executable_sha256_after_execution": digest,
        "binary_unchanged_during_execution": True,
    }


class ReceiptRetentionTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.repo = self.root / "repo"
        self.repo.mkdir()
        self.plan = self.root / "build-plan.json"
        self.boundary = self.root / "runner-temp" / "boundary.json"
        self.output = self.root / "runner-temp" / "staged"
        self.github_output = self.root / "github-output"
        write_json(self.plan, {"affected_packages": ["go/example"]})

    def inventory(self, full_build: str = "false", shard_index: str = "-1") -> str:
        retention.inventory(
            self.repo, self.plan, HEAD, full_build, shard_index, self.boundary, self.github_output
        )
        return json.loads(self.boundary.read_text(encoding="utf-8"))["selection"]

    def add_attempt(self, *, attempt: str = ATTEMPT, commit: str = HEAD) -> Path:
        directory = self.repo / retention.RECEIPT_ROOT / f"run-{attempt}"
        directory.mkdir(parents=True)
        baseline = control("baseline", retention.PASS_MARKER, 0, False, BASELINE_SHA)
        mutant = control("mutant", retention.FAIL_MARKER, 1, True, MUTANT_SHA)
        write_json(directory / "run-state.json", {"status": "pass", "attempt": attempt})
        clean_status_sha256 = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        write_json(
            directory / "input-manifest-prebuild.json",
            {
                "candidate_commit": commit,
                "candidate_checkout_status": "",
                "candidate_checkout_status_sha256": clean_status_sha256,
            },
        )
        package_id = "path+file:///repo/code/packages/rust#board-vm-bluetooth@0.1.0"
        source_rows = [
            {
                "path": "code/packages/rust/board-vm-bluetooth/src/macos_core_bluetooth.rs",
                "mode": "100644",
                "sha256": "5" * 64,
            }
        ]
        runs = [
            {
                "name": row["run_label"],
                "copy": {"source_manifest": source_rows},
                "artifact_path": row["argv"][0],
                "artifact_sha256_before_execution": row["executable_sha256_before_execution"],
                "artifact_package_id": package_id,
                "control": copy.deepcopy(row),
            }
            for row in (baseline, mutant)
        ]
        write_json(
            directory / "latest.json",
            {
                "schema": "BVMS58-native-waiter-control-v2",
                "status": "PASS",
                "candidate_commit": commit,
                "candidate_checkout_status_sha256_before": clean_status_sha256,
                "candidate_checkout_status_sha256_after": clean_status_sha256,
                "runs": runs,
            },
        )
        write_json(directory / "admitted-supervisor.json", {"source_sha256": "4" * 64})
        for name in (
            "metadata-canonical.json",
            "metadata-baseline.json",
            "metadata-mutant.json",
            "phase-inputs-before-cargo.json",
        ):
            write_json(directory / name, {"candidate_commit": commit})
        for name in (
            "source-manifest-canonical-prebuild.json",
            "source-manifest-baseline-prebuild.json",
            "source-manifest-mutant-prebuild.json",
            "source-manifest-baseline.json",
            "source-manifest-mutant.json",
        ):
            write_json(directory / name, source_rows)
        for label, digest in (("baseline", BASELINE_SHA), ("mutant", MUTANT_SHA)):
            write_json(
                directory / f"artifact-{label}.json",
                {
                    "package_id": package_id,
                    "target": {"name": "macos_no_radio"},
                    "feature_argument": "macos-no-radio-tests",
                    "path": f"/receipt/executables/{label}",
                    "sha256_before_execution": digest,
                    "retained_sha256": digest,
                },
            )
        write_json(directory / "control-baseline.json", baseline)
        write_json(directory / "control-mutant.json", mutant)
        write_json(directory / "commands" / "001-cargo.json", {"argv": ["cargo"], "stdout": "ok"})
        (directory / "executables").mkdir()
        (directory / "executables" / "native-binary").write_bytes(b"not uploadable")
        (directory / "source-projections").mkdir()
        (directory / "source-projections" / "source.rs").write_text("not uploadable", encoding="utf-8")
        return directory

    def test_plan_selection_is_positive_negative_and_indeterminate(self) -> None:
        self.assertEqual(self.inventory(), "none")
        self.assertEqual(
            self.github_output.read_text(encoding="utf-8").strip(), "selection=none"
        )

        write_json(
            self.plan,
            {
                "affected_packages": ["rust/board-vm-bluetooth"],
                "platform_overrides": {"darwin": {"affected_packages": ["go/example"]}},
            },
        )
        self.assertEqual(self.inventory(), "none")

        write_json(
            self.plan,
            {
                "affected_packages": ["go/example"],
                "platform_overrides": {"darwin": {"affected_packages": ["rust/board-vm-bluetooth"]}},
            },
        )
        self.assertEqual(self.inventory(), "selected")

        self.plan.write_text("{bad json", encoding="utf-8")
        self.assertEqual(self.inventory(), "indeterminate")

        write_json(self.plan, {"affected_packages": "rust/board-vm-bluetooth"})
        self.assertEqual(self.inventory(), "indeterminate")

    def test_full_build_uses_exact_persisted_shard_package_names(self) -> None:
        write_json(
            self.plan,
            {
                "force": True,
                "affected_packages": None,
                "shards": [
                    {"index": 0, "package_names": ["rust/board-vm-bluetooth"]},
                    {"index": 1, "package_names": ["go/example"]},
                ],
            },
        )
        self.assertEqual(self.inventory("true", "0"), "selected")
        self.assertEqual(self.inventory("true", "1"), "none")
        write_json(self.plan, {"force": True, "affected_packages": None})
        self.assertEqual(self.inventory("true", "0"), "indeterminate")

    def test_unsharded_force_plan_with_null_affected_packages_selects_controller(self) -> None:
        write_json(self.plan, {"force": True, "affected_packages": None})
        self.assertEqual(self.inventory("false", "-1"), "selected")

    def test_darwin_override_precedes_null_top_level_affected_list(self) -> None:
        write_json(
            self.plan,
            {
                "affected_packages": None,
                "platform_overrides": {"darwin": {"affected_packages": ["go/example"]}},
            },
        )
        self.assertEqual(self.inventory(), "none")

    def test_force_selects_all_known_packages_even_with_explicit_list(self) -> None:
        write_json(self.plan, {"force": True, "affected_packages": ["go/example"]})
        self.assertEqual(self.inventory(), "selected")

    def test_valid_plan_without_ble_package_is_a_no_match(self) -> None:
        self.plan.write_text(
            json.dumps(
                {
                    "schema_version": 1,
                    "force": False,
                    "packages": [{"name": "go/example"}],
                    "affected_packages": ["go/example"],
                }
            ),
            encoding="utf-8",
        )
        self.assertEqual(self.inventory(), "none")

    def test_selected_success_stages_correlated_controller_receipts_only(self) -> None:
        write_json(self.plan, {"affected_packages": ["rust/board-vm-bluetooth"]})
        self.assertEqual(self.inventory(), "selected")
        attempt = self.add_attempt()
        retention.stage(self.repo, self.boundary, HEAD, "success", self.output)

        staged_attempt = self.output / "attempts" / attempt.name
        self.assertTrue((staged_attempt / "latest.json").is_file())
        self.assertTrue((staged_attempt / "run-state.json").is_file())
        self.assertTrue((staged_attempt / "control-baseline.json").is_file())
        self.assertTrue((staged_attempt / "control-mutant.json").is_file())
        self.assertTrue((staged_attempt / "commands" / "001-cargo.json").is_file())
        self.assertFalse((staged_attempt / "executables").exists())
        self.assertFalse((staged_attempt / "source-projections").exists())
        self.assertEqual(
            json.loads((self.output / "workflow-boundary.json").read_text())["checkout_head"],
            HEAD,
        )

    def test_selected_success_without_current_attempt_fails(self) -> None:
        write_json(self.plan, {"affected_packages": ["rust/board-vm-bluetooth"]})
        self.inventory()
        with self.assertRaisesRegex(retention.ReceiptError, "exactly one fresh"):
            retention.stage(self.repo, self.boundary, HEAD, "success", self.output)

    def test_same_commit_stale_attempt_is_excluded_by_inventory_boundary(self) -> None:
        write_json(self.plan, {"affected_packages": ["rust/board-vm-bluetooth"]})
        stale = self.add_attempt(attempt="b" * 32)
        self.inventory()
        stale.unlink(missing_ok=True) if stale.is_file() else None
        with self.assertRaisesRegex(retention.ReceiptError, "exactly one fresh"):
            retention.stage(self.repo, self.boundary, HEAD, "success", self.output)

    def test_attempt_directory_must_match_run_state_attempt(self) -> None:
        write_json(self.plan, {"affected_packages": ["rust/board-vm-bluetooth"]})
        self.inventory()
        attempt = self.add_attempt(attempt="b" * 32)
        write_json(attempt / "run-state.json", {"status": "pass", "attempt": ATTEMPT})
        with self.assertRaisesRegex(retention.ReceiptError, "basename"):
            retention.stage(self.repo, self.boundary, HEAD, "success", self.output)

    def test_candidate_head_mismatch_fails_selected_success(self) -> None:
        write_json(self.plan, {"affected_packages": ["rust/board-vm-bluetooth"]})
        self.inventory()
        self.add_attempt(commit="0" * 40)
        with self.assertRaisesRegex(retention.ReceiptError, "actual checkout HEAD"):
            retention.stage(self.repo, self.boundary, HEAD, "success", self.output)

    def test_control_mismatch_fails_selected_success(self) -> None:
        write_json(self.plan, {"affected_packages": ["rust/board-vm-bluetooth"]})
        self.inventory()
        attempt = self.add_attempt()
        direct = json.loads((attempt / "control-mutant.json").read_text())
        direct["returncode"] = 101
        write_json(attempt / "control-mutant.json", direct)
        with self.assertRaisesRegex(retention.ReceiptError, "fields disagree"):
            retention.stage(self.repo, self.boundary, HEAD, "success", self.output)

    def test_control_without_native_invocation_argv_fails(self) -> None:
        write_json(self.plan, {"affected_packages": ["rust/board-vm-bluetooth"]})
        self.inventory()
        attempt = self.add_attempt()
        direct = json.loads((attempt / "control-mutant.json").read_text())
        direct.pop("argv")
        write_json(attempt / "control-mutant.json", direct)
        latest = json.loads((attempt / "latest.json").read_text())
        latest["runs"][1]["control"].pop("argv")
        write_json(attempt / "latest.json", latest)
        with self.assertRaisesRegex(retention.ReceiptError, "argv"):
            retention.stage(self.repo, self.boundary, HEAD, "success", self.output)

    def test_qualification_uses_the_staged_receipt_bytes(self) -> None:
        write_json(self.plan, {"affected_packages": ["rust/board-vm-bluetooth"]})
        self.inventory()
        attempt = self.add_attempt()
        stage_attempt = retention._stage_attempt

        def stage_then_change_source(source: Path, destination: Path) -> None:
            stage_attempt(source, destination)
            write_json(source / "latest.json", {"status": "tampered after staging"})

        with mock.patch.object(retention, "_stage_attempt", side_effect=stage_then_change_source):
            retention.stage(self.repo, self.boundary, HEAD, "success", self.output)
        self.assertEqual(
            json.loads((self.output / "attempts" / attempt.name / "latest.json").read_text())["status"],
            "PASS",
        )

    def test_failed_build_stages_partial_receipts_without_qualification(self) -> None:
        write_json(self.plan, {"affected_packages": ["rust/board-vm-bluetooth"]})
        self.inventory()
        attempt = self.add_attempt()
        retention.stage(self.repo, self.boundary, HEAD, "failure", self.output)
        self.assertTrue((self.output / "attempts" / attempt.name / "control-baseline.json").is_file())

    def test_indeterminate_selection_is_not_a_no_match(self) -> None:
        self.plan.write_text("{bad json", encoding="utf-8")
        self.assertEqual(self.inventory(), "indeterminate")
        with self.assertRaisesRegex(retention.ReceiptError, "indeterminate"):
            retention.stage(self.repo, self.boundary, HEAD, "success", self.output)
        self.assertTrue((self.output / "workflow-boundary.json").is_file())

    def test_valid_no_match_keeps_unrelated_build_unqualified_and_unstaged(self) -> None:
        self.assertEqual(self.inventory(), "none")
        retention.stage(self.repo, self.boundary, HEAD, "success", self.output)
        self.assertFalse(self.output.exists())

    def test_workflow_wires_only_the_existing_controller_invocation(self) -> None:
        workflow = (ROOT / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8")
        capture = workflow.index("- name: Capture BLE waiter receipt boundary")
        build = workflow.index("- name: Build and test affected packages")
        full_build = workflow.index("- name: Full build on main merge")
        stage = workflow.index("- name: Stage and validate BLE waiter receipts")
        upload = workflow.index("- name: Upload BLE waiter receipts")
        self.assertLess(capture, build)
        self.assertLess(build, full_build)
        self.assertLess(full_build, stage)
        self.assertLess(stage, upload)
        self.assertIn("if: runner.os == 'macOS'", workflow[capture:build])
        self.assertIn("--checkout-head \"$(git rev-parse HEAD)\"", workflow[capture:build])
        self.assertIn("matrix.shard_index", workflow[capture:build])
        self.assertIn("--shard-index \"$MATRIX_SHARD_INDEX\"", workflow[capture:build])
        self.assertIn("steps.pr_build.outcome", workflow[stage:upload])
        self.assertIn("steps.full_build.outcome", workflow[stage:upload])
        upload_block = workflow[upload:workflow.find("\n      - name:", upload + 1)]
        self.assertIn("if: always() && runner.os == 'macOS'", upload_block)
        self.assertIn(
            "uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9",
            upload_block,
        )
        self.assertIn("github.run_id", upload_block)
        self.assertIn("github.run_attempt", upload_block)
        self.assertIn("matrix.label", upload_block)
        self.assertIn("runner.temp }}/ble-write-receipts", upload_block)
        self.assertNotIn(".tools/receipts", upload_block)
        self.assertNotIn("board_vm_bluetooth_write_controls.py", workflow[capture:upload])
        self.assertIn(
            "test_ci_ble_receipt_retention.py", workflow
        )

    def test_existing_ci_contract_and_ocaml_pins_remain_invoked(self) -> None:
        workflow = (ROOT / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8")
        self.assertIn("test_ci_gate_registry.py", workflow)
        self.assertIn("test_ocaml_toolchain_lock.py", workflow)
        self.assertIn("actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9", workflow)


if __name__ == "__main__":
    unittest.main()

