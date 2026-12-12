from __future__ import annotations

import copy
import hashlib
import importlib
import io
import json
import os
import runpy
import shutil
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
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

    def test_plan_selection_rejects_malformed_package_and_shard_records(self) -> None:
        base = {
            "schema_version": 1,
            "force": False,
            "packages": [{"name": "go/example"}, {"name": "rust/board-vm-bluetooth"}],
            "affected_packages": ["go/example"],
        }
        malformed = [
            ([], False, -1),
            ({**base, "schema_version": "1"}, False, -1),
            ({**base, "packages": "bad"}, False, -1),
            ({**base, "packages": [{"name": "go/example"}, {"name": "go/example"}]}, False, -1),
            ({key: value for key, value in base.items() if key != "affected_packages"}, False, -1),
            ({**base, "force": "false"}, False, -1),
            ({**base, "affected_packages": [3]}, False, -1),
            ({**base, "affected_packages": ["go/example", "go/example"]}, False, -1),
            ({**base, "affected_packages": ["unknown/package"]}, False, -1),
            ({**base, "platform_overrides": []}, False, -1),
            ({**base, "platform_overrides": {"darwin": []}}, False, -1),
            ({**base, "platform_overrides": {"darwin": {}}}, False, -1),
            ({**base, "platform_overrides": {"darwin": {"affected_packages": ["unknown/package"]}}}, False, -1),
            ({**base, "force": False}, True, 0),
            ({**base, "pr_sharding_selected": False}, False, 0),
            ({**base, "pr_sharding_selected": True, "affected_packages": None}, False, 0),
            ({**base, "pr_sharding_selected": True, "pr_shards": []}, False, 0),
            ({**base, "force": True, "shards": "bad"}, True, 0),
            ({**base, "force": True, "shards": [{"index": 0, "package_names": ["unknown/package"]}]}, True, 0),
            (
                {**base, "force": True, "shards": [
                    {"index": 0, "package_names": ["go/example"]},
                    {"index": 0, "package_names": ["rust/board-vm-bluetooth"]},
                ]},
                True,
                0,
            ),
            ({**base, "affected_packages": ["go/example"]}, False, -2),
        ]
        for index, (document, full_build, shard_index) in enumerate(malformed):
            with self.subTest(index=index):
                self.plan.write_text(json.dumps(document), encoding="utf-8")
                selection, plan_hash = retention._plan_selection(
                    self.plan, full_build, shard_index
                )
                self.assertEqual(selection, "indeterminate")
                self.assertRegex(plan_hash or "", r"^[0-9a-f]{64}$")

        pr_shard = {
            **base,
            "pr_sharding_selected": True,
            "affected_packages": ["go/example"],
            "pr_shards": [{"index": 3, "package_names": ["rust/board-vm-bluetooth"]}],
        }
        self.plan.write_text(json.dumps(pr_shard), encoding="utf-8")
        self.assertEqual(retention._plan_selection(self.plan, False, 3)[0], "selected")

    def test_inventory_rejects_invalid_selectors_and_receipt_roots(self) -> None:
        for args, message in (
            (("bad", "false", "-1"), "checkout HEAD"),
            ((HEAD, "yes", "-1"), "full-build selector"),
            ((HEAD, "false", "not-an-index"), "shard index"),
        ):
            with self.subTest(message=message), self.assertRaisesRegex(retention.ReceiptError, message):
                retention.inventory(
                    self.repo, self.plan, args[0], args[1], args[2],
                    self.boundary, None,
                )

        selection = retention.inventory(
            self.repo, self.plan, HEAD, "false", "-1", self.boundary, None
        )
        self.assertEqual(selection, 0)
        self.assertTrue(self.boundary.is_file())

        external = self.root / "outside"
        external.mkdir()
        link_repo = self.root / "link-repo"
        link_repo.mkdir()
        (link_repo / ".tools").symlink_to(external, target_is_directory=True)
        with self.assertRaisesRegex(retention.ReceiptError, "symlink ancestor"):
            retention._attempt_dirs(link_repo)

        root_repo = self.root / "root-repo"
        root_path = root_repo / retention.RECEIPT_ROOT
        root_path.parent.mkdir(parents=True)
        root_path.symlink_to(external, target_is_directory=True)
        with self.assertRaisesRegex(retention.ReceiptError, "symlink ancestor"):
            retention._attempt_dirs(root_repo)

        file_repo = self.root / "file-repo"
        file_root = file_repo / retention.RECEIPT_ROOT
        file_root.parent.mkdir(parents=True)
        file_root.write_text("not a directory", encoding="utf-8")
        with self.assertRaisesRegex(retention.ReceiptError, "regular directory"):
            retention._attempt_dirs(file_repo)

    def test_receipt_readers_and_copy_refuse_links_bad_json_and_wrong_roots(self) -> None:
        good = self.root / "good.json"
        good.write_text("{}", encoding="utf-8")
        link = self.root / "link.json"
        link.symlink_to(good)
        directory = self.root / "directory.json"
        directory.mkdir()
        invalid = self.root / "invalid.json"
        invalid.write_bytes(b"\xff")
        array = self.root / "array.json"
        array.write_text("[]", encoding="utf-8")
        for path in (link, directory):
            with self.subTest(path=path.name), self.assertRaisesRegex(retention.ReceiptError, "regular file"):
                retention._read_json_value(path)
        for path in (invalid,):
            with self.subTest(path=path.name), self.assertRaisesRegex(retention.ReceiptError, "unreadable JSON"):
                retention._read_json_value(path)
        with self.assertRaisesRegex(retention.ReceiptError, "root is not an object"):
            retention._read_json(array)

        destination = self.root / "copied.json"
        self.assertFalse(retention._copy_regular(link, destination))
        self.assertFalse(retention._copy_regular(directory, destination))
        self.assertFalse(destination.exists())

        attempt_link = self.root / "run-link"
        attempt_link.symlink_to(self.repo, target_is_directory=True)
        with self.assertRaisesRegex(retention.ReceiptError, "regular directory"):
            retention._stage_attempt(attempt_link, self.root / "attempt-output")

        attempt = self.root / "run-real"
        attempt.mkdir()
        command_link = self.root / "commands-link"
        command_link.mkdir()
        (attempt / "commands").symlink_to(command_link, target_is_directory=True)
        with self.assertRaisesRegex(retention.ReceiptError, "commands path"):
            retention._stage_attempt(attempt, self.root / "attempt-output")

    def test_control_qualifier_rejects_each_native_receipt_mismatch(self) -> None:
        baseline = control("baseline", retention.PASS_MARKER, 0, False, BASELINE_SHA)
        outer = {
            "artifact_path": baseline["argv"][0],
            "artifact_sha256_before_execution": BASELINE_SHA,
        }

        def check(mutator, message: str) -> None:
            direct = copy.deepcopy(baseline)
            nested = copy.deepcopy(baseline)
            outer_record = copy.deepcopy(outer)
            mutator(direct, nested, outer_record)
            with self.subTest(message=message), self.assertRaisesRegex(retention.ReceiptError, message):
                retention._correlate_control(
                    direct, nested, outer_record, "baseline", retention.PASS_MARKER, 0, False
                )

        check(lambda d, n, o: (d.update(run_label="other"), n.update(run_label="other")), "label or mutant")
        check(lambda d, n, o: (d.update(mutant=True), n.update(mutant=True)), "label or mutant")
        check(lambda d, n, o: (d.update(argv=["only-one"]), n.update(argv=["only-one"])), "argv")
        check(lambda d, n, o: (d.update(argv=["exe", "wrong"]), n.update(argv=["exe", "wrong"])), "argv")
        check(lambda d, n, o: (o.update(artifact_path="other"),), "selected Cargo artifact")
        check(lambda d, n, o: (o.update(artifact_sha256_before_execution="f" * 64),), "selected Cargo artifact")
        check(lambda d, n, o: (d.update(status="failed"), n.update(status="failed")), "ordinary completion")
        check(lambda d, n, o: (d.update(returncode=101), n.update(returncode=101)), "ordinary completion")
        check(lambda d, n, o: (d.update(timed_out=True), n.update(timed_out=True)), "timed out")
        check(lambda d, n, o: (d.update(launch_error="spawn failed"), n.update(launch_error="spawn failed")), "timed out")
        check(lambda d, n, o: (d.update(binary_unchanged_during_execution=False), n.update(binary_unchanged_during_execution=False)), "changed")
        check(lambda d, n, o: (d.update(executable_sha256_before_execution="bad"), n.update(executable_sha256_before_execution="bad"), o.update(artifact_sha256_before_execution="bad")), "hash is absent")
        check(lambda d, n, o: (d.update(executable_sha256_after_execution="3" * 64), n.update(executable_sha256_after_execution="3" * 64)), "hash is absent")
        check(lambda d, n, o: (d.update(stdout=None), n.update(stdout=None)), "stdout or stderr")
        check(lambda d, n, o: (d.update(stderr=None), n.update(stderr=None)), "stdout or stderr")
        check(lambda d, n, o: (d.update(stdout="no marker"), n.update(stdout="no marker")), "expected marker")
        check(lambda d, n, o: (d.update(stdout=retention.PASS_MARKER + "\n" + retention.PASS_MARKER), n.update(stdout=retention.PASS_MARKER + "\n" + retention.PASS_MARKER)), "expected marker")
        check(lambda d, n, o: (d.update(stderr=retention.PASS_MARKER), n.update(stderr=retention.PASS_MARKER)), "stderr")

    def test_qualifier_rejects_source_tool_and_artifact_receipt_mutations(self) -> None:
        source_attempt = self.add_attempt()

        def json_change(attempt: Path, name: str, update) -> None:
            path = attempt / name
            value = json.loads(path.read_text(encoding="utf-8"))
            update(value)
            write_json(path, value)

        cases = [
            ("run-state.json", lambda a: json_change(a, "run-state.json", lambda x: x.update(status="failed")), "run-state"),
            ("input-manifest-prebuild.json", lambda a: json_change(a, "input-manifest-prebuild.json", lambda x: x.update(candidate_commit="0" * 40)), "actual checkout HEAD"),
            ("latest.json", lambda a: json_change(a, "latest.json", lambda x: x.update(candidate_checkout_status_sha256_after="0" * 64)), "status hashes"),
            ("dirty-status", lambda a: (json_change(a, "input-manifest-prebuild.json", lambda x: x.update(candidate_checkout_status="dirty", candidate_checkout_status_sha256=hashlib.sha256(b"dirty").hexdigest())), json_change(a, "latest.json", lambda x: x.update(candidate_checkout_status_sha256_before=hashlib.sha256(b"dirty").hexdigest(), candidate_checkout_status_sha256_after=hashlib.sha256(b"dirty").hexdigest()))), "does not match its retained hash"),
            ("latest.json", lambda a: json_change(a, "latest.json", lambda x: x.update(schema="wrong")), "not a passing native waiter"),
            ("latest.json", lambda a: json_change(a, "latest.json", lambda x: x.update(candidate_commit="0" * 40)), "actual checkout HEAD"),
            ("latest.json", lambda a: json_change(a, "latest.json", lambda x: x.update(runs=[])), "exactly two controls"),
            ("latest.json", lambda a: json_change(a, "latest.json", lambda x: x.update(runs=["bad", "bad"])), "run entry is malformed"),
            ("duplicate-label", lambda a: json_change(a, "latest.json", lambda x: x["runs"][1].update(name="baseline")), "repeats a control label"),
            ("missing-mutant", lambda a: json_change(a, "latest.json", lambda x: x["runs"][1].update(name="other")), "missing baseline or mutant"),
            ("required", lambda a: (a / "metadata-canonical.json").unlink(), "missing retained source/tool receipts"),
            ("canonical-prebuild", lambda a: write_json(a / "source-manifest-canonical-prebuild.json", []), "canonical prebuild source manifest"),
            ("baseline-postbuild", lambda a: write_json(a / "source-manifest-baseline.json", []), "baseline source manifest"),
            ("phase-inputs-before-cargo.json", lambda a: json_change(a, "phase-inputs-before-cargo.json", lambda x: x.update(candidate_commit="0" * 40)), "command plan"),
            ("commands", lambda a: shutil.rmtree(a / "commands"), "command receipts"),
            ("empty-commands", lambda a: ((a / "commands" / "001-cargo.json").unlink()), "no retained command"),
            ("bad-command", lambda a: (a / "commands" / "001-cargo.json").write_text("not json", encoding="utf-8"), "unreadable JSON"),
            ("copy-manifest", lambda a: json_change(a, "latest.json", lambda x: x["runs"][0]["copy"].update(source_manifest=[])), "source manifest differs"),
            ("feature", lambda a: json_change(a, "artifact-baseline.json", lambda x: x.update(feature_argument="other")), "no-radio feature"),
            ("package", lambda a: json_change(a, "artifact-baseline.json", lambda x: x.update(package_id="path+file:///other")), "another package"),
            ("target", lambda a: json_change(a, "artifact-baseline.json", lambda x: x.update(target={"name": "other"})), "native test target"),
            ("hash", lambda a: json_change(a, "artifact-baseline.json", lambda x: x.update(sha256_before_execution="0" * 64)), "hashes do not agree"),
            ("outer-package", lambda a: json_change(a, "latest.json", lambda x: x["runs"][0].update(artifact_package_id="other")), "package differs"),
            ("retained-hash", lambda a: json_change(a, "artifact-baseline.json", lambda x: x.update(retained_sha256="0" * 64)), "retained Cargo artifact hash"),
        ]
        for index, (label, mutate, message) in enumerate(cases):
            with self.subTest(label=label):
                case_attempt = self.root / f"case-{index}" / source_attempt.name
                case_attempt.parent.mkdir()
                shutil.copytree(source_attempt, case_attempt)
                mutate(case_attempt)
                with self.assertRaisesRegex(retention.ReceiptError, message):
                    retention._qualify_attempt(case_attempt, HEAD)

    def test_stage_rejects_malformed_boundaries_staging_paths_and_multiple_attempts(self) -> None:
        def run_bad_boundary(document: object, message: str) -> None:
            boundary = self.root / f"boundary-{message.replace(' ', '-')}.json"
            write_json(boundary, document)
            github_output = self.root / f"status-{message.replace(' ', '-')}"
            with self.subTest(message=message), self.assertRaisesRegex(retention.ReceiptError, message):
                retention.stage(
                    self.repo, boundary, HEAD, "success",
                    self.root / f"bad-stage-{message.replace(' ', '-')}", github_output,
                )
            self.assertFalse(github_output.exists())

        base_boundary = {
            "schema": retention.BOUNDARY_SCHEMA,
            "checkout_head": HEAD,
            "selection": "selected",
            "preexisting_attempts": [],
        }
        run_bad_boundary({**base_boundary, "schema": "wrong"}, "schema")
        run_bad_boundary({**base_boundary, "checkout_head": "0" * 40}, "actual checkout")
        run_bad_boundary({**base_boundary, "selection": "unknown"}, "selection")
        run_bad_boundary({**base_boundary, "preexisting_attempts": "bad"}, "inventory")

        boundary = self.root / "selected-boundary.json"
        write_json(boundary, base_boundary)
        symlink_output = self.root / "symlink-output"
        target = self.root / "target-output"
        target.mkdir()
        symlink_output.symlink_to(target, target_is_directory=True)
        with self.assertRaisesRegex(retention.ReceiptError, "staging directory"):
            retention.stage(self.repo, boundary, HEAD, "success", symlink_output)
        nonempty_output = self.root / "nonempty-output"
        nonempty_output.mkdir()
        (nonempty_output / "existing.json").write_text("{}", encoding="utf-8")
        with self.assertRaisesRegex(retention.ReceiptError, "staging directory"):
            retention.stage(self.repo, boundary, HEAD, "success", nonempty_output)
        empty_output = self.root / "empty-output"
        empty_output.mkdir()
        with self.assertRaisesRegex(retention.ReceiptError, "staging directory"):
            retention.stage(self.repo, boundary, HEAD, "success", empty_output)
        file_output = self.root / "file-output"
        file_output.write_text("not a directory", encoding="utf-8")
        with self.assertRaisesRegex(retention.ReceiptError, "staging directory"):
            retention.stage(self.repo, boundary, HEAD, "success", file_output)

        second = self.add_attempt(attempt="b" * 32)
        self.add_attempt(attempt=ATTEMPT)
        multi_output = self.root / "multiple-attempts"
        with self.assertRaisesRegex(retention.ReceiptError, "exactly one fresh"):
            retention.stage(self.repo, boundary, HEAD, "success", multi_output)
        self.assertTrue((multi_output / "attempts" / second.name / "control-baseline.json").is_file())

    def test_stage_claim_is_private_and_readiness_is_written_only_after_completion(self) -> None:
        write_json(self.plan, {"affected_packages": ["rust/board-vm-bluetooth"]})
        self.inventory()
        self.add_attempt()
        output_status = self.root / "github-output-stage"
        retention.stage(
            self.repo, self.boundary, HEAD, "success", self.output, output_status
        )
        self.assertEqual(self.output.stat().st_mode & 0o777, 0o700)
        self.assertEqual(output_status.read_text(encoding="utf-8"), "upload_ready=true\n")

        stale_output = self.root / "stale-stage"
        stale_output.mkdir()
        (stale_output / "old.json").write_text("{}", encoding="utf-8")
        stale_status = self.root / "github-output-stale"
        with self.assertRaisesRegex(retention.ReceiptError, "staging directory"):
            retention.stage(
                self.repo, self.boundary, HEAD, "success", stale_output, stale_status
            )
        self.assertFalse(stale_status.exists())

    def test_existing_empty_stage_is_rejected_before_any_boundary_copy(self) -> None:
        write_json(self.plan, {"affected_packages": ["rust/board-vm-bluetooth"]})
        self.inventory()
        self.output.mkdir()

        with self.assertRaisesRegex(retention.ReceiptError, "staging directory"):
            retention.stage(self.repo, self.boundary, HEAD, "failure", self.output)

        self.assertEqual(list(self.output.iterdir()), [])

    def test_boundary_copy_race_does_not_create_an_upload_ready_output(self) -> None:
        write_json(self.plan, {"affected_packages": ["rust/board-vm-bluetooth"]})
        self.inventory()
        output_status = self.root / "github-output-boundary-race"
        copy_regular = retention._copy_regular

        def disappear_boundary(source: Path, destination: Path) -> bool:
            if source == self.boundary:
                return False
            return copy_regular(source, destination)

        with (
            mock.patch.object(retention, "_copy_regular", side_effect=disappear_boundary),
            self.assertRaisesRegex(retention.ReceiptError, "stage workflow boundary"),
        ):
            retention.stage(
                self.repo, self.boundary, HEAD, "failure", self.output, output_status
            )
        self.assertFalse(output_status.exists())
        self.assertFalse((self.output / "workflow-boundary.json").exists())

    def test_untrusted_stage_parent_and_failed_readiness_write_fail_closed(self) -> None:
        write_json(self.plan, {"affected_packages": ["rust/board-vm-bluetooth"]})
        self.inventory()
        real_parent = self.root / "real-parent"
        real_parent.mkdir()
        linked_parent = self.root / "linked-parent"
        linked_parent.symlink_to(real_parent, target_is_directory=True)
        with self.assertRaisesRegex(
            retention.ReceiptError, "parent must be an existing real directory"
        ):
            retention.stage(
                self.repo,
                self.boundary,
                HEAD,
                "failure",
                linked_parent / "stage",
                self.root / "github-output-parent-link",
            )
        output_status = self.root / "github-output-public-stage"
        previous_umask = os.umask(0o777)
        try:
            with self.assertRaisesRegex(retention.ReceiptError, "not private"):
                retention.stage(
                    self.repo, self.boundary, HEAD, "failure", self.output, output_status
                )
        finally:
            os.umask(previous_umask)
            if self.output.exists():
                self.output.chmod(0o700)
        self.assertFalse(output_status.exists())
        with self.assertRaisesRegex(retention.ReceiptError, "cannot record upload readiness"):
            retention._set_upload_ready(self.root)

    def test_cli_parser_dispatch_and_receipt_error_exit(self) -> None:
        with self.assertRaises(SystemExit) as help_exit:
            retention.main(["--help"])
        self.assertEqual(help_exit.exception.code, 0)

        write_json(self.plan, {"affected_packages": ["go/example"]})
        cli_boundary = self.root / "cli" / "boundary.json"
        github_output = self.root / "cli" / "github-output"
        with redirect_stdout(io.StringIO()):
            self.assertEqual(
                retention.main([
                    "inventory", "--repo", str(self.repo), "--plan", str(self.plan),
                    "--checkout-head", HEAD, "--full-build", "false", "--shard-index", "-1",
                    "--boundary", str(cli_boundary), "--github-output", str(github_output),
                ]),
                0,
            )
            self.assertEqual(
                retention.main([
                    "stage", "--repo", str(self.repo), "--boundary", str(cli_boundary),
                    "--checkout-head", HEAD, "--build-outcome", "success",
                    "--output-dir", str(self.root / "cli-stage"),
                    "--github-output", str(self.root / "cli-stage-output"),
                ]),
                0,
            )

        error_stream = io.StringIO()
        with redirect_stderr(error_stream), redirect_stdout(io.StringIO()):
            code = retention.main([
                "inventory", "--repo", str(self.repo), "--plan", str(self.plan),
                "--checkout-head", "invalid", "--full-build", "false", "--shard-index", "-1",
                "--boundary", str(self.root / "bad-cli-boundary.json"),
                "--github-output", str(self.root / "bad-cli-output"),
            ])
        self.assertEqual(code, 1)
        self.assertIn("::error::actual checkout HEAD", error_stream.getvalue())

        argv = [str(ROOT / "code/scripts/ci_ble_receipt_retention.py"), "--help"]
        saved_argv = sys.argv
        try:
            sys.argv = argv
            with redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as script_exit:
                runpy.run_path(argv[0], run_name="__main__")
            self.assertEqual(script_exit.exception.code, 0)
        finally:
            sys.argv = saved_argv

    def test_plan_reader_refuses_missing_and_invalid_utf8_files(self) -> None:
        missing = self.root / "missing-plan.json"
        self.assertEqual(retention._plan_selection(missing, False, -1), ("indeterminate", None))

        self.plan.write_bytes(b"\xff")
        selection, digest = retention._plan_selection(self.plan, False, -1)
        self.assertEqual(selection, "indeterminate")
        self.assertEqual(digest, None)

    def test_stage_does_not_copy_stale_or_non_attempt_directories(self) -> None:
        write_json(self.plan, {"affected_packages": ["rust/board-vm-bluetooth"]})
        stale = self.add_attempt(attempt="b" * 32)
        boundary = {
            "schema": retention.BOUNDARY_SCHEMA,
            "checkout_head": HEAD,
            "selection": "selected",
            "preexisting_attempts": [stale.name],
        }
        write_json(self.boundary, boundary)
        # A matching name is old even when its contents look like a passing run.
        with self.assertRaisesRegex(retention.ReceiptError, "exactly one fresh"):
            retention.stage(self.repo, self.boundary, HEAD, "success", self.output)
        self.assertFalse((self.output / "attempts").exists())

        invalid_attempt = self.repo / retention.RECEIPT_ROOT / "run-not-a-uuid"
        invalid_attempt.mkdir()
        write_json(invalid_attempt / "latest.json", {"status": "unqualified"})
        invalid_output = self.root / "invalid-attempt-stage"
        with self.assertRaisesRegex(retention.ReceiptError, "exactly one fresh"):
            retention.stage(self.repo, self.boundary, HEAD, "success", invalid_output)
        self.assertEqual(
            json.loads(
                (invalid_output / "attempts" / "run-not-a-uuid" / "latest.json").read_text()
            ),
            {"status": "unqualified"},
        )

    def test_stage_rejects_invalid_head_before_touching_output(self) -> None:
        boundary = self.root / "valid-boundary.json"
        write_json(
            boundary,
            {
                "schema": retention.BOUNDARY_SCHEMA,
                "checkout_head": HEAD,
                "selection": "selected",
                "preexisting_attempts": [],
            },
        )
        with self.assertRaisesRegex(retention.ReceiptError, "actual checkout HEAD"):
            retention.stage(self.repo, boundary, "short", "success", self.output)
        self.assertFalse(self.output.exists())

    def test_unselected_stage_returns_without_creating_staging_directory(self) -> None:
        boundary = self.root / "none-boundary.json"
        write_json(
            boundary,
            {
                "schema": retention.BOUNDARY_SCHEMA,
                "checkout_head": HEAD,
                "selection": "none",
                "preexisting_attempts": "malformed but irrelevant when not selected",
            },
        )
        self.assertEqual(retention.stage(self.repo, boundary, HEAD, "success", self.output), 0)
        self.assertFalse(self.output.exists())

    def test_selected_success_stages_correlated_controller_receipts_only(self) -> None:
        write_json(self.plan, {"affected_packages": ["rust/board-vm-bluetooth"]})
        self.assertEqual(self.inventory(), "selected")
        attempt = self.add_attempt()
        (attempt / "commands" / "note.txt").write_text("not a receipt", encoding="utf-8")
        outside_command = self.root / "outside-command.json"
        write_json(outside_command, {"should": "not be staged"})
        (attempt / "commands" / "002-linked.json").symlink_to(outside_command)
        retention.stage(self.repo, self.boundary, HEAD, "success", self.output)

        staged_attempt = self.output / "attempts" / attempt.name
        self.assertTrue((staged_attempt / "latest.json").is_file())
        self.assertTrue((staged_attempt / "run-state.json").is_file())
        self.assertTrue((staged_attempt / "control-baseline.json").is_file())
        self.assertTrue((staged_attempt / "control-mutant.json").is_file())
        self.assertTrue((staged_attempt / "commands" / "001-cargo.json").is_file())
        self.assertEqual(
            {path.name for path in (staged_attempt / "commands").iterdir()},
            {"001-cargo.json"},
        )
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
        retention.stage(
            self.repo, self.boundary, HEAD, "failure", self.output, self.github_output
        )
        self.assertTrue((self.output / "attempts" / attempt.name / "control-baseline.json").is_file())
        self.assertIn("upload_ready=true\n", self.github_output.read_text(encoding="utf-8"))

    def test_qualification_failure_keeps_complete_diagnostic_stage_uploadable(self) -> None:
        write_json(self.plan, {"affected_packages": ["rust/board-vm-bluetooth"]})
        self.inventory()
        attempt = self.add_attempt()
        latest = json.loads((attempt / "latest.json").read_text(encoding="utf-8"))
        latest["status"] = "FAIL"
        write_json(attempt / "latest.json", latest)
        output_status = self.root / "github-output-qualification-failure"

        with self.assertRaisesRegex(
            retention.ReceiptError, "not a passing native waiter control"
        ):
            retention.stage(
                self.repo, self.boundary, HEAD, "success", self.output, output_status
            )

        self.assertTrue(
            output_status.is_file(),
            "complete safe diagnostic bytes need an upload-ready workflow output",
        )
        self.assertEqual(output_status.read_text(encoding="utf-8"), "upload_ready=true\n")
        staged_latest = self.output / "attempts" / attempt.name / "latest.json"
        self.assertEqual(staged_latest.read_bytes(), (attempt / "latest.json").read_bytes())

    def test_indeterminate_selection_is_not_a_no_match(self) -> None:
        self.plan.write_text("{bad json", encoding="utf-8")
        self.assertEqual(self.inventory(), "indeterminate")
        with self.assertRaisesRegex(retention.ReceiptError, "indeterminate"):
            retention.stage(
                self.repo, self.boundary, HEAD, "success", self.output, self.github_output
            )
        self.assertTrue((self.output / "workflow-boundary.json").is_file())
        self.assertIn("upload_ready=true\n", self.github_output.read_text(encoding="utf-8"))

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
        self.assertIn("id: ble_receipt_stage", workflow[stage:upload])
        self.assertIn('--github-output "$GITHUB_OUTPUT"', workflow[stage:upload])
        upload_block = workflow[upload:workflow.find("\n      - name:", upload + 1)]
        self.assertIn("if: always() && runner.os == 'macOS'", upload_block)
        self.assertIn("steps.ble_receipt_stage.outputs.upload_ready == 'true'", upload_block)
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

