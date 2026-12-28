"""Bounded mutation, byte preflight and hostile adapter qualification cases.

Seeds and budgets below are deliberately fixed. These tests exercise contracts,
not universal parser safety, Python source proof, or kernel confinement.
"""

from __future__ import annotations

import argparse
import contextlib
import copy
import hashlib
import io
import json
import os
import random
import tempfile
import unittest
from dataclasses import replace
from pathlib import Path
from unittest.mock import patch

from fixture_path_support import trusted_temporary_root
from test_lifecycle import _context, _inputs, _publication_files

import scalar_affine_vm_experiment.lifecycle as core
from scalar_affine_vm_experiment import cli


def _has_posix_pinned_filesystem() -> bool:
    required = (os.open, os.stat, os.link, os.unlink, os.mkdir)
    return (
        os.name == "posix"
        and hasattr(os, "O_DIRECTORY")
        and hasattr(os, "O_NOFOLLOW")
        and hasattr(os, "supports_dir_fd")
        and all(operation in os.supports_dir_fd for operation in required)
    )


@unittest.skipUnless(_has_posix_pinned_filesystem(), "POSIX pinned-directory adapter is unsupported on this host")
class TrustedTemporaryRootAliasTests(unittest.TestCase):
    def test_trusted_fixture_root_canonicalizes_alias_but_untrusted_symlink_stays_denied(self):
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary).resolve(strict=True)
            canonical_parent = base / "private" / "var"
            canonical_parent.mkdir(parents=True)
            alias = base / "var"
            alias.symlink_to(Path("private") / "var", target_is_directory=True)
            raw_fixture_root = alias / "fixture"
            raw_fixture_root.mkdir()

            # This reproduces the Darwin system-alias path shape on Linux. The
            # existing no-follow adapter must reject the raw alias path.
            with self.assertRaises(OSError) as old_path_error:
                cli._open_directory(raw_fixture_root)

            fixture_root = trusted_temporary_root(raw_fixture_root)
            self.assertEqual(
                fixture_root,
                raw_fixture_root.resolve(strict=True),
                f"trusted temp root was not canonicalized after raw alias failure: {old_path_error.exception}",
            )
            descriptor = cli._open_directory(fixture_root)
            os.close(descriptor)

            outside = canonical_parent / "outside"
            outside.mkdir()
            selected_alias = fixture_root / "untrusted-parent"
            selected_alias.symlink_to(outside, target_is_directory=True)
            with self.assertRaises(OSError):
                cli._open_directory(selected_alias)


class ClosedFormatTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.files = core.TrainingRun(_inputs()).run()
        cls.partial = core.TrainingRun(_inputs()).run(stop_at=137)
        cls.bundle = {name: cls.files[name] for name in ("graph.json", "vm-state.json", "inventory.json")}
        cls.inventory_sha = hashlib.sha256(cls.bundle["inventory.json"]).hexdigest()
        cls.request = core.compact_bytes({"format": "NN59-inference-input-v1", "rows": [{"id": "a", "x": 1}]})

    def test_context_closed_schema_and_count_boundaries(self):
        original = json.loads(_context())
        mutations = [
            ("format", "bad"),
            ("run_id", "../escape"),
            ("run_id", "a" * 33),
            ("source_revision", "A" * 40),
            ("source_files", []),
            ("runtime", "x" * 33),
            ("runtime", "é"),
            ("platform", "x" * 65),
            ("packages", []),
            ("packages", [{"name": "x", "version": "0"}] * 9),
            ("source_files", original["source_files"] * 2),
        ]
        for key, value in mutations:
            changed = copy.deepcopy(original)
            changed[key] = value
            with self.subTest(key=key, value=str(value)[:30]), self.assertRaises(core.ContractError):
                core.validate_context(core.compact_bytes(changed))
        for key, value in [("name", "x" * 49), ("version", "x" * 33), ("name", "é")]:
            changed = copy.deepcopy(original)
            changed["packages"][0][key] = value
            with self.subTest(package=key), self.assertRaises(core.ContractError):
                core.validate_context(core.compact_bytes(changed))
        for path in ("../x", "/absolute", "a\\b", "a//b", "a/./b", "é"):
            changed = copy.deepcopy(original)
            changed["source_files"] = [{"path": path, "sha256": "0" * 64}]
            with self.subTest(path=path), self.assertRaises(core.ContractError):
                core.validate_context(core.compact_bytes(changed))
        changed = copy.deepcopy(original)
        changed["source_files"] = changed["source_files"][1:]
        with self.assertRaises(core.ContractError):
            core.validate_context(core.compact_bytes(changed))
        with self.assertRaises(core.ContractError):
            core.validate_context(b" " * 4097)
        with self.assertRaises(core.ContractError):
            core.validate_context(core.compact_bytes(original) + b" ")
        # Reachable 16-source and 8-package counts; 17th/9th must refuse.
        changed = copy.deepcopy(original)
        for index in range(16 - len(changed["source_files"])):
            changed["source_files"].append({"path": f"z{index}.py", "sha256": "0" * 64})
        changed["packages"] = [{"name": f"p{i}", "version": "v" * 32} for i in range(8)]
        changed["runtime"] = "r" * 32
        changed["platform"] = "p" * 64
        changed["run_id"] = "r" * 32
        core.validate_context(core.compact_bytes(changed))
        changed["source_files"].append({"path": "zz.py", "sha256": "0" * 64})
        with self.assertRaises(core.ContractError):
            core.validate_context(core.compact_bytes(changed))

    def test_config_numeric_kinds_digests_unknowns_and_graph_templates(self):
        config = json.loads(self.files["run-config.json"])
        for key, values in {
            "format": ["v0"],
            "dataset_id": ["other"],
            "graph_sha256": ["0" * 64],
            "learning_rate": [1, True, 0.02],
            "epochs": [True, 100.0, 99],
            "steps_per_epoch": [True, 4.0, 5],
            "schedule_version": ["shuffle"],
        }.items():
            for value in values:
                changed = copy.deepcopy(config)
                changed[key] = value
                with self.subTest(key=key, value=value), self.assertRaises(core.ContractError):
                    core._load_config(core.compact_bytes(changed), self.files["dataset.jsonl"], self.files["graph.json"])
        for key in ("test_accuracy", "minimum_accuracy_delta"):
            changed = copy.deepcopy(config)
            changed["acceptance"][key] = True
            with self.assertRaises(core.ContractError):
                core._load_config(core.compact_bytes(changed), self.files["dataset.jsonl"], self.files["graph.json"])
        graph = json.loads(self.files["graph.json"])
        variants = []
        for key, value in [("format", "bad"), ("nodes", []), ("edges", []), ("nodes", None)]:
            changed = copy.deepcopy(graph)
            changed[key] = value
            variants.append(changed)
        for container, index, key, value in [
            ("nodes", 0, "id", "foreign"),
            ("nodes", 1, "annotations", {"nn.op": "constant", "nn.value": 1}),
            ("edges", 0, "weight", 0),
            ("edges", 0, "annotations", {"nn.trainable": 1, "nn.param": "weight"}),
            ("edges", 2, "weight", 2.0),
        ]:
            changed = copy.deepcopy(graph)
            changed[container][index][key] = value
            variants.append(changed)
        for value in variants:
            with self.subTest(graph=value), self.assertRaises(core.ContractError):
                core._load_graph(core.compact_bytes(value))
        for raw in (b'{"format":"x","extra":1}', b'{"format":0,"format":1}', b"{} "):
            with self.assertRaises(core.ContractError):
                core._load_graph(raw)

    def test_all_format_byte_preflights_and_valid_payload_caps(self):
        limits = {
            "dataset.jsonl": 4096,
            "run-config.json": 4096,
            "graph.json": 4096,
            "instruction-trace.json": 8192,
            "vm-state.json": 4096,
            "resume-checkpoint.json": 32768,
            "inventory.json": 4096,
            "inference-input.json": 4096,
            "inference-output.json": 4096,
            "run_receipt.json": 32768,
        }
        for name, limit in limits.items():
            self.assertLessEqual(len(self.files[name]), limit)
            # Exact size passes byte preflight, then JSON shape fails. One-over
            # fails preflight even when UTF-8 decoding would otherwise fail.
            with self.subTest(name=name), self.assertRaises(core.ContractError) as caught:
                core.parse_json_bytes(b" " * limit, limit)
            self.assertNotIn("oversized", str(caught.exception))
            with self.assertRaisesRegex(core.ContractError, "oversized"):
                core.parse_json_bytes(b"\xff" * (limit + 1), limit)
        self.assertEqual(len(self.files["instruction-trace.json"]), 4439)
        self.assertLessEqual(sum(map(len, self.files.values())), 102400)
        self.assertLessEqual(sum(map(len, self.bundle.values())), 16384)
        # Three independently capped 4096-byte bundle members cannot reach
        # aggregate 16384. The tighter member guard wins for oversized bundles.
        with self.assertRaises(core.ContractError):
            core.infer(dict.fromkeys(self.bundle, b" " * 5462), self.request, self.inventory_sha)

    def test_checkpoint_identity_cursor_prefix_partial_matrix(self):
        checkpoint = json.loads(self.partial["resume-checkpoint.json"])
        mutations = []
        for key, value in [
            ("format", "bad"),
            ("dataset_sha256", "0" * 64),
            ("config_sha256", "0" * 64),
            ("graph_sha256", "0" * 64),
            ("model_id", "0" * 64),
            ("sequence_id", "bad"),
            ("next_step", True),
            ("next_step", 401),
            ("state_snapshot_utf8", None),
            ("state_snapshot_utf8", "x" * 4097),
            ("completed_epoch_prefix", []),
            ("state_sha256", False),
        ]:
            changed = copy.deepcopy(checkpoint)
            changed[key] = value
            mutations.append(changed)
        for key, value in [("epoch", 2), ("squared_error_sum", -1.0), ("squared_error_sum", 1), ("true_negative", True), ("true_positive", 5)]:
            changed = copy.deepcopy(checkpoint)
            changed["completed_epoch_prefix"][0][key] = value
            mutations.append(changed)
        for key, value in [
            ("epoch", True),
            ("sample_count", True),
            ("epoch", 99),
            ("sample_count", 2),
            ("squared_error_sum", -1.0),
            ("squared_error_sum", 0),
            ("true_negative", 2),
        ]:
            changed = copy.deepcopy(checkpoint)
            changed["partial_epoch_accumulator"][key] = value
            mutations.append(changed)
        changed = copy.deepcopy(checkpoint)
        changed["completed_epoch_prefix"].reverse()
        mutations.append(changed)
        for index, value in enumerate(mutations):
            with self.subTest(index=index), self.assertRaises(core.ContractError):
                core.TrainingRun(_inputs(), core.compact_bytes(value))
        complete = json.loads(self.files["resume-checkpoint.json"])
        complete["partial_epoch_accumulator"] = {}
        with self.assertRaises(core.ContractError):
            core.TrainingRun(_inputs(), core.compact_bytes(complete))
        for cursor in (0, 1, 4, 137, 399, 400):
            files = core.TrainingRun(_inputs()).run(stop_at=cursor)
            restored = core.TrainingRun(_inputs(), files["resume-checkpoint.json"])
            self.assertEqual(restored.state.next_sample_index, cursor)
        for cursor in (-1, 401, True, 1.0):
            with self.assertRaises(core.ContractError):
                core.TrainingRun(_inputs()).run(stop_at=cursor)

    def test_inference_rows_inventory_and_state_matrix(self):
        for rows in (
            [],
            [{"id": "a", "x": True}],
            [{"id": "a", "x": 1.0}],
            [{"id": "a", "x": 5}],
            [{"id": "a", "x": 0}],
            [{"id": "é", "x": 1}],
            [{"id": "x" * 33, "x": 1}],
            [{"id": "a", "x": 1}] * 9,
        ):
            request = core.compact_bytes({"format": "NN59-inference-input-v1", "rows": rows})
            with self.subTest(rows=rows), self.assertRaises(core.ContractError):
                core.infer(self.bundle, request, self.inventory_sha)
        for count in (1, 8):
            request = core.compact_bytes({"format": "NN59-inference-input-v1", "rows": [{"id": f"r{i}", "x": (-4 if i % 2 else 4)} for i in range(count)]})
            self.assertEqual(len(json.loads(core.infer(self.bundle, request, self.inventory_sha))["results"]), count)
        for name in ("graph.json", "vm-state.json", "inventory.json"):
            changed = dict(self.bundle)
            changed[name] = b"{}"
            sha = hashlib.sha256(changed["inventory.json"]).hexdigest()
            with self.subTest(name=name), self.assertRaises((ValueError, core.ContractError)):
                core.infer(changed, self.request, sha)
        changed = dict(self.bundle)
        changed["sibling.json"] = b"{}"
        with self.assertRaises(core.ContractError):
            core.infer(changed, self.request, self.inventory_sha)
        # Rehashing an incomplete state cannot turn it into a completed model.
        changed = dict(self.bundle)
        changed["vm-state.json"] = self.partial["vm-state.json"]
        inventory = json.loads(changed["inventory.json"])
        inventory["files"][1]["bytes"] = len(changed["vm-state.json"])
        inventory["files"][1]["sha256"] = hashlib.sha256(changed["vm-state.json"]).hexdigest()
        changed["inventory.json"] = core.compact_bytes(inventory)
        with self.assertRaises(core.ContractError):
            core.infer(changed, self.request, hashlib.sha256(changed["inventory.json"]).hexdigest())

    def test_bounded_seeded_fuzz_and_parser_shape_edges(self):
        rng = random.Random(590059)
        for _ in range(512):
            raw = rng.randbytes(rng.randrange(0, 256))
            try:
                core.parse_json_bytes(raw)
            except core.ContractError:
                pass
        for raw in (b"1e999", b"1.0000000000000000000000000", b"{", b"]", b'"unterminated', b'"\\uD800"', b'{"' + b"a" * 129 + b'":0}'):
            with self.subTest(raw=raw[:20]), self.assertRaises(core.ContractError):
                core.parse_json_bytes(raw)
        self.assertEqual(core.parse_json_bytes(b'{"a":"[\\"{]"}'), {"a": '["{]'})
        self.assertEqual(core.parse_json_bytes(b'"' + b"a" * 128 + b'"'), "a" * 128)
        self.assertEqual(core.parse_json_bytes(b"[" * 5 + b"0" + b"]" * 5), [[[[[0]]]]])
        with self.assertRaises(core.ContractError):
            core.compact_bytes(float("nan"))

    def test_vm_output_and_projection_guards_detect_mutants(self):
        run = core.TrainingRun(_inputs())
        for result in ({"y": True}, {"y": float("inf")}, {"wrong": 1.0}, None):
            operations = core.VmOperations(
                compile_forward=core.DEFAULT_VM_OPERATIONS.compile_forward,
                training_step=core.DEFAULT_VM_OPERATIONS.training_step,
                forward=lambda _module, _inputs, result=result: result,
            )
            with self.assertRaises(core.ContractError):
                core._scores(run.module, run.state, list(core.TRAIN_ROWS), vm_operations=operations)
        for rows in ([("a", True, 1)], [("a", 0, 1)]):
            with self.assertRaises(core.ContractError):
                core._scores(run.module, run.state, rows)
        for values in ([float("inf")], [1e308], []):
            with self.assertRaises(core.ContractError):
                core._metrics([("a", 1, 1)], values)
        with self.assertRaises(core.ContractError):
            core._make_projection(replace(run.module, parameter_bindings=()), run.state)
        for field, value in [("version", 99), ("model_id", "0" * 64)]:
            projection = core._make_projection(run.module, run.state)
            operations = core.VmOperations(
                compile_forward=lambda _graph, projection=projection, field=field, value=value: replace(
                    projection, **{field: value}
                ),
                training_step=core.DEFAULT_VM_OPERATIONS.training_step,
                forward=core.DEFAULT_VM_OPERATIONS.forward,
            )
            with self.assertRaises(core.ContractError):
                core._make_projection(run.module, run.state, vm_operations=operations)
        for result in ({"loss": True, "prediction": 1.0}, {"loss": float("inf"), "prediction": 1.0}):
            operations = core.VmOperations(
                compile_forward=core.DEFAULT_VM_OPERATIONS.compile_forward,
                training_step=lambda *_args, result=result, **_kwargs: (result, run.state),
                forward=core.DEFAULT_VM_OPERATIONS.forward,
            )
            with self.assertRaises(core.ContractError):
                core.TrainingRun(_inputs(), vm_operations=operations).run(stop_at=1)


class UnsupportedFilesystemCapabilityTests(unittest.TestCase):
    """An unsupported native adapter must refuse before touching host files."""

    @contextlib.contextmanager
    def _missing_native_backend(self):
        with contextlib.ExitStack() as stack:
            stack.enter_context(patch.object(cli.os, "O_DIRECTORY", None, create=True))
            stack.enter_context(patch.object(cli.os, "O_NOFOLLOW", None, create=True))
            stack.enter_context(patch.object(cli.os, "supports_dir_fd", set(), create=True))
            yield

    def test_open_and_read_adapters_type_refuse_before_filesystem_calls(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = trusted_temporary_root(temporary)
            selected = root / "selected.json"
            selected.write_bytes(b"sentinel")
            with (
                self._missing_native_backend(),
                patch.object(cli.os, "open") as open_call,
                patch.object(cli.os, "stat") as stat_call,
                self.assertRaisesRegex(core.ContractError, "pinned directory-relative") as opened,
            ):
                cli._open_directory(root)
            self.assertIn("unsupported", str(opened.exception))
            open_call.assert_not_called()
            stat_call.assert_not_called()
            with (
                self._missing_native_backend(),
                patch.object(cli.os, "open") as open_call,
                patch.object(cli.os, "stat") as stat_call,
                self.assertRaisesRegex(core.ContractError, "pinned directory-relative") as read,
            ):
                cli._read_bounded(selected, 4096)
            self.assertIn("unsupported", str(read.exception))
            open_call.assert_not_called()
            stat_call.assert_not_called()
            self.assertEqual(selected.read_bytes(), b"sentinel")

    def test_train_resume_and_infer_refuse_without_reads_vm_or_output_mutation(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = trusted_temporary_root(temporary)
            run_root = root / "runs"
            run_root.mkdir()
            existing_run = run_root / "existing"
            existing_run.mkdir()
            checkpoint = existing_run / "resume-checkpoint.json"
            checkpoint.write_bytes(b"checkpoint sentinel")
            bundle = root / "bundle"
            bundle.mkdir()
            bundle_file = bundle / "graph.json"
            bundle_file.write_bytes(b"bundle sentinel")
            selected = root / "input.json"
            selected.write_bytes(b"input sentinel")
            output = root / "output"
            output.mkdir()
            output_sentinel = output / "keep.txt"
            output_sentinel.write_bytes(b"output sentinel")

            cases = (
                ["train", "--run-root", str(run_root), "--context-json", _context("new").decode()],
                ["resume", "--run-root", str(run_root), "--source-run-id", "existing", "--context-json", _context("resumed").decode()],
                ["infer", "--bundle-root", str(bundle), "--input-file", str(selected), "--output-root", str(output), "--expected-inventory-sha256", "0" * 64],
            )
            before = {p.relative_to(root): p.read_bytes() for p in root.rglob("*") if p.is_file()}
            with (
                self._missing_native_backend(),
                patch.object(cli.os, "open") as open_call,
                patch.object(cli.os, "mkdir") as mkdir_call,
                patch.object(cli.os, "link") as link_call,
                patch.object(cli.os, "unlink") as unlink_call,
                patch.object(cli, "_read_bounded") as read_call,
                patch.object(cli, "TrainingRun") as training,
                patch("sys.stderr", new=io.StringIO()) as errors,
            ):
                for argv in cases:
                    with self.subTest(mode=argv[0]), self.assertRaises(SystemExit) as raised:
                        cli.main(argv)
                    self.assertEqual(raised.exception.code, 1)
                    self.assertIn("unsupported", errors.getvalue())
                    errors.seek(0)
                    errors.truncate(0)
                read_call.assert_not_called()
                training.assert_not_called()
                for operation in (open_call, mkdir_call, link_call, unlink_call):
                    operation.assert_not_called()
            after = {p.relative_to(root): p.read_bytes() for p in root.rglob("*") if p.is_file()}
            self.assertEqual(after, before)
            self.assertEqual(list(run_root.iterdir()), [existing_run])


@unittest.skipUnless(_has_posix_pinned_filesystem(), "POSIX pinned-directory adapter is unsupported on this host")
class ScopedAdapterTests(unittest.TestCase):
    def test_read_bindings_independence_denial_and_native_links(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = trusted_temporary_root(temporary)
            (root / "a").write_bytes(b"a")
            (root / "b").write_bytes(b"b")
            left = cli._ReadScope(root, {"a": 1})
            right = cli._ReadScope(root, {"b": 1})
            try:
                self.assertEqual(left.read("a"), b"a")
                self.assertEqual(right.read("b"), b"b")
                for name in ("b", "../b", "/b", "a/b", "a\\b"):
                    with self.subTest(name=name), self.assertRaises(core.ContractError):
                        left.read(name)
                self.assertFalse(hasattr(left, "write"))
                self.assertFalse(hasattr(left, "list"))
            finally:
                left.close()
                right.close()
            (root / "link").symlink_to(root / "a")
            with self.assertRaises(core.ContractError):
                cli._read_bounded(root / "link", 2)
            (root / "linked-root").symlink_to(root, target_is_directory=True)
            with self.assertRaises(OSError):
                cli._read_bounded(root / "linked-root" / "a", 2)
            with self.assertRaises(core.ContractError):
                cli._read_bounded(root / "a", 0)

    def test_pinned_parent_survives_replacement_without_touching_outside(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = trusted_temporary_root(temporary)
            selected = root / "selected"
            selected.mkdir()
            outside = root / "outside"
            outside.mkdir()
            destination = cli._create_run_directory(selected, "owned")
            selected.rename(root / "retained")
            selected.symlink_to(outside, target_is_directory=True)
            cli._write_run(selected, "owned", _publication_files(), prepared_directory=destination)
            self.assertEqual((root / "retained" / "owned" / "run_receipt.json").read_bytes(), b"complete")
            self.assertEqual(list(outside.iterdir()), [])

    def test_precommit_close_failure_and_postcommit_stream_failure(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = trusted_temporary_root(temporary)
            fd = cli._open_directory(root)
            actual_close = os.close

            def close_then_fault(descriptor):
                actual_close(descriptor)
                if descriptor != fd:
                    raise OSError("close fault")

            try:
                with patch.object(cli.os, "close", side_effect=close_then_fault), self.assertRaises(OSError):
                    cli._atomic_create_at(fd, "run_receipt.json", b"receipt")
                self.assertFalse((root / "run_receipt.json").exists())
                cli._atomic_create_at(fd, "run_receipt.json", b"receipt")
                with patch("builtins.print", side_effect=BrokenPipeError()):
                    cli._report("NN59 committed")
                self.assertEqual((root / "run_receipt.json").read_bytes(), b"receipt")
            finally:
                actual_close(fd)

    def test_exact_output_allowlists_and_byte_limits(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = trusted_temporary_root(temporary)
            fd = cli._open_directory(root)
            try:
                for name in ("../run_receipt.json", "foreign.json", "graph.json"):
                    with self.assertRaises(core.ContractError):
                        cli._atomic_create_at(fd, name, b"good")
                for name, limit in (("run_receipt.json", 32768), ("inference-output.json", 4096)):
                    with self.assertRaises(core.ContractError):
                        cli._atomic_create_at(fd, name, b"x" * (limit + 1))
                with self.assertRaises(core.ContractError):
                    cli._write_exclusive_at(fd, "foreign.json", b"good")
                for name in ("../x", "/x", "a/b", "a\\b"):
                    with self.assertRaises(core.ContractError):
                        cli._read_at(fd, name, 10)
            finally:
                os.close(fd)
            for files in ({"sibling.json": b"bad"}, {**_publication_files(), "dataset.jsonl": b"x" * 4097}, {"run_receipt.json": b"incomplete"}):
                with self.assertRaises(core.ContractError):
                    cli._write_run(root, "invalid", files)
            self.assertFalse((root / "invalid").exists())

    def test_mode_read_recording_no_context_io_and_denied_binding(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = trusted_temporary_root(temporary)
            reads = []
            actual = cli._read_at

            def recording(fd, name, limit):
                reads.append(name)
                return actual(fd, name, limit)

            with patch.object(cli, "_read_at", side_effect=recording), patch("sys.stdout", new=io.StringIO()):
                self.assertEqual(cli.main(["train", "--run-root", str(root), "--context-json", _context("first").decode(), "--checkpoint-at", "137"]), 0)
            self.assertEqual(reads[:3], ["rows.jsonl", "run-config.json", "graph.json"])
            self.assertNotIn("context.json", reads)
            reads.clear()
            with patch.object(cli, "_read_at", side_effect=recording), patch("sys.stdout", new=io.StringIO()):
                self.assertEqual(cli.main(["resume", "--run-root", str(root), "--source-run-id", "first", "--context-json", _context("second").decode()]), 0)
            self.assertEqual(reads[:4], ["rows.jsonl", "run-config.json", "graph.json", "resume-checkpoint.json"])
            receipt = json.loads((root / "second" / "run_receipt.json").read_bytes())
            reads.clear()
            with patch.object(cli, "_read_at", side_effect=recording), patch("sys.stdout", new=io.StringIO()):
                self.assertEqual(
                    cli.main(
                        [
                            "infer",
                            "--bundle-root",
                            str(root / "second"),
                            "--input-file",
                            str(root / "second" / "inference-input.json"),
                            "--output-root",
                            str(root / "inference"),
                            "--expected-inventory-sha256",
                            receipt["inference_bundle_inventory_sha256"],
                        ]
                    ),
                    0,
                )
            self.assertEqual(reads[:4], ["graph.json", "vm-state.json", "inventory.json", "inference-input.json"])
            self.assertNotIn("rows.jsonl", reads)
            with (
                patch.object(cli, "_read_bounded", side_effect=PermissionError("denied")),
                patch.object(cli, "TrainingRun") as vm,
                patch("sys.stderr", new=io.StringIO()),
                self.assertRaises(SystemExit),
            ):
                cli.main(["train", "--run-root", str(root), "--context-json", _context("denied").decode()])
            vm.assert_not_called()


@unittest.skipUnless(_has_posix_pinned_filesystem(), "POSIX pinned-directory publisher is unsupported on this host")
class PublicationFailureMatrix(unittest.TestCase):
    def test_foreign_stage_symlink_and_hardlink_sentinels_are_preserved(self):
        for kind in ("symlink", "hardlink"):
            with self.subTest(kind=kind), tempfile.TemporaryDirectory() as temporary:
                root = trusted_temporary_root(temporary)
                sentinel = root / "sentinel"
                sentinel.write_bytes(b"outside")
                stage = root / cli._stage_name(b"payload")
                if kind == "symlink":
                    stage.symlink_to(sentinel)
                else:
                    os.link(sentinel, stage)
                fd = cli._open_directory(root)
                try:
                    with self.assertRaises(FileExistsError):
                        cli._atomic_create_at(fd, "run_receipt.json", b"payload")
                finally:
                    os.close(fd)
                self.assertEqual(sentinel.read_bytes(), b"outside")
                self.assertTrue(stage.exists())
                self.assertFalse((root / "run_receipt.json").exists())

    def test_stage_fstat_failure_retains_one_possible_orphan_and_closes_writer(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = trusted_temporary_root(temporary)
            fd = cli._open_directory(root)
            actual_close = os.close
            closed = []

            def record_close(descriptor):
                closed.append(descriptor)
                actual_close(descriptor)

            try:
                with (
                    patch.object(cli.os, "fstat", side_effect=OSError("identity unavailable")),
                    patch.object(cli.os, "close", side_effect=record_close),
                    self.assertRaisesRegex(core.ContractError, "possible orphan"),
                ):
                    cli._atomic_create_at(fd, "run_receipt.json", b"payload")
                self.assertEqual(len(closed), 1)
                self.assertNotEqual(closed[0], fd)
                self.assertEqual([p.name for p in root.iterdir()], [cli._stage_name(b"payload")])
            finally:
                actual_close(fd)

    def test_published_token_is_consumed_and_cannot_release_replacement_alias(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = trusted_temporary_root(temporary)
            fd = cli._open_directory(root)
            try:
                stage = cli._OwnedStage(fd, "run_receipt.json", b"payload")
                self.assertIsNone(stage.publish())
                os.link("run_receipt.json", cli._stage_name(b"payload"), src_dir_fd=fd, dst_dir_fd=fd)
                self.assertIsNone(stage.release_alias())
                with self.assertRaisesRegex(core.ContractError, "consumed"):
                    stage.publish()
                self.assertEqual((root / cli._stage_name(b"payload")).read_bytes(), b"payload")
                self.assertEqual((root / "run_receipt.json").read_bytes(), b"payload")
            finally:
                os.close(fd)

    def test_unsupported_publisher_and_invalid_cli_inputs_fail_before_vm(self):
        with patch.object(cli.os, "supports_dir_fd", set()), patch.object(cli, "TrainingRun") as vm, self.assertRaises(core.ContractError):
            cli._require_atomic_publisher()
        vm.assert_not_called()
        cases = [
            ["train", "--run-root", "/unopened", "--context-json", "{}", "--checkpoint-at", "400"],
            ["infer", "--bundle-root", "/unopened", "--input-file", "/unopened", "--output-root", "/unopened", "--expected-inventory-sha256", "bad"],
        ]
        for argv in cases:
            with self.subTest(argv=argv), patch.object(cli, "_read_bounded") as read, patch("sys.stderr", new=io.StringIO()), self.assertRaises(SystemExit):
                cli.main(argv)
            read.assert_not_called()

    def test_payload_write_and_readback_faults_leave_incomplete_directory(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = trusted_temporary_root(temporary)
            for label, target, effect in [("write", "_write_all", OSError("disk full")), ("readback", "_read_at", None)]:
                with self.subTest(label=label):
                    binding = patch.object(cli, target, side_effect=effect) if effect else patch.object(cli, target, return_value=b"wrong")
                    with binding, self.assertRaises((OSError, core.ContractError)):
                        cli._write_run(root, label, _publication_files())
                    self.assertFalse((root / label / "run_receipt.json").exists())

    def test_changed_input_is_rejected_and_pinned_read_is_closed(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = trusted_temporary_root(temporary)
            (root / "payload").write_bytes(b"a")
            fd = cli._open_directory(root)
            real_fstat = os.fstat

            def wrong_identity(descriptor):
                actual = real_fstat(descriptor)
                values = list(actual)
                values[1] += 1
                return os.stat_result(values)

            try:
                with patch.object(cli.os, "fstat", side_effect=wrong_identity), self.assertRaisesRegex(core.ContractError, "entry changed"):
                    cli._read_at(fd, "payload", 10)
            finally:
                os.close(fd)


class SeededLifecycleProperties(unittest.TestCase):
    def test_checkpoint_resume_and_dataset_mutants_fixed_budget(self):
        rng = random.Random(590137)
        expected = core.TrainingRun(_inputs()).run()["vm-state.json"]
        for _ in range(64):
            cursor = rng.randrange(0, 401)
            prefix = core.TrainingRun(_inputs()).run(stop_at=cursor)
            resumed = core.TrainingRun(_inputs("continued"), prefix["resume-checkpoint.json"]).run()
            self.assertEqual(resumed["vm-state.json"], expected)
            rows = core.expected_dataset_bytes().splitlines(keepends=True)
            index = rng.randrange(8)
            row = json.loads(rows[index])
            row["partition"] = "test" if row["partition"] == "train" else "train"
            rows[index] = core.compact_bytes(row) + b"\n"
            with self.assertRaises(core.ContractError):
                core._load_dataset(b"".join(rows))

    @unittest.skipUnless(_has_posix_pinned_filesystem(), "POSIX pinned-directory reads are unsupported on this host")
    def test_actual_reader_exact_byte_limits_and_one_over(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = trusted_temporary_root(temporary) / "bounded"
            for limit in (128, 4096, 8192, 16384, 32768):
                path.write_bytes(b"x" * limit)
                self.assertEqual(len(cli._read_bounded(path, limit)), limit)
                path.write_bytes(b"x" * (limit + 1))
                with self.subTest(limit=limit), self.assertRaisesRegex(core.ContractError, "exceeds"):
                    cli._read_bounded(path, limit)


if __name__ == "__main__":
    unittest.main()


class InstalledInputBindingTests(unittest.TestCase):
    """Three exact selected resources, with exhaustive presence combinations.

    The parser and path selector are checked independently from schema admission;
    random bytes below exercise the real outer read/parser, never a fake trainer.
    """

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="nn59-bindings-")
        self.addCleanup(self.temp.cleanup)
        self.root = trusted_temporary_root(self.temp.name)
        self.runs = self.root / "runs"
        self.runs.mkdir()
        inputs = _inputs()
        self.paths = []
        for name, raw in (("dataset with space", inputs.dataset_raw), ("config", inputs.config_raw), ("graph", inputs.graph_raw)):
            path = self.root / name
            path.write_bytes(raw)
            self.paths.append(path)

    def _args(self, values):
        return argparse.Namespace(**dict(zip(("dataset_file", "config_file", "graph_file"), values, strict=True)))

    def _argv(self, pairs, mode="train"):
        lifecycle_flags = ["--checkpoint-at", "1"] if mode == "train" else ["--source-run-id", "source"]
        return [mode, "--run-root", str(self.runs), "--context-json", _context().decode("utf-8"), *lifecycle_flags, *pairs]

    def _flags(self, values):
        return [token for flag, value in zip(("--dataset-file", "--config-file", "--graph-file"), values, strict=True)
                if value is not None for token in (flag, str(value))]

    def _refuse(self, pairs, message, code=1, mode="train"):
        with contextlib.redirect_stderr(io.StringIO()) as errors, self.assertRaises(SystemExit) as raised:
            cli.main(self._argv(pairs, mode))
        self.assertEqual(raised.exception.code, code)
        self.assertIn(message, errors.getvalue())
        self.assertEqual(list(self.runs.iterdir()), [])

    def test_presence_all_eight_subsets_and_empty_each_position(self):
        self.assertEqual(cli._training_paths(self._args([None] * 3)), (cli.DATASET_PATH, cli.CONFIG_PATH, cli.GRAPH_PATH))
        self.assertEqual(cli._training_paths(self._args([str(p) for p in self.paths])), tuple(self.paths))
        for mask in range(1, 7):
            values = [str(p) if mask & (1 << index) else None for index, p in enumerate(self.paths)]
            with self.subTest(mask=mask), patch.object(cli, "_read_bounded", side_effect=AssertionError("must not read")):
                self._refuse(self._flags(values), "must be supplied together")
        for index in range(3):
            values = [str(p) for p in self.paths]
            values[index] = ""
            with self.subTest(empty=index), patch.object(cli, "_read_bounded", side_effect=AssertionError("must not read")):
                self._refuse(self._flags(values), "must not be empty")

    def test_duplicate_each_selector_and_unknown_option_are_parser_errors(self):
        flags = self._flags(self.paths)
        for flag in ("--dataset-file", "--config-file", "--graph-file"):
            with self.subTest(flag=flag):
                self._refuse([*flags, flag, str(self.paths[0])], "may be supplied only once", 2)
        self._refuse([*flags, "--repo-root", str(self.root)], "unrecognized arguments", 2)

    @unittest.skipUnless(_has_posix_pinned_filesystem(), "filesystem input binding is unsupported on this host")
    def test_real_explicit_training_uses_selected_bytes(self):
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(cli.main(self._argv(self._flags(self.paths))), 0)
        outputs = list(self.runs.iterdir())
        self.assertEqual(len(outputs), 1)
        for name, path in zip(("dataset.jsonl", "run-config.json", "graph.json"), self.paths, strict=True):
            self.assertEqual((outputs[0] / name).read_bytes(), path.read_bytes())
        self.assertEqual(json.loads((outputs[0] / "resume-checkpoint.json").read_bytes())["next_step"], 1)
        self.assertFalse((outputs[0] / "run_receipt.json").exists())

    @unittest.skipUnless(_has_posix_pinned_filesystem(), "POSIX no-follow input controls are unsupported on this host")
    def test_selected_input_bound_regular_file_and_symlink_controls(self):
        for index in range(3):
            original = self.paths[index].read_bytes()
            with self.subTest(oversize=index):
                self.paths[index].write_bytes(b"x" * 4097)
                self._refuse(self._flags(self.paths), "exceeds 4096 byte limit")
                self.paths[index].write_bytes(original)
            with self.subTest(directory=index):
                values = list(self.paths)
                values[index] = self.root
                self._refuse(self._flags(values), "regular file")
            with self.subTest(symlink=index):
                link = self.root / f"link-{index}"
                link.symlink_to(self.paths[index])
                values = list(self.paths)
                values[index] = link
                self._refuse(self._flags(values), "regular file")
        exact = self.root / "exact-cap"
        exact.write_bytes(b"x" * 4096)
        self.assertEqual(cli._read_bounded(exact, core.MAX_INPUT), b"x" * 4096)

    @unittest.skipUnless(_has_posix_pinned_filesystem(), "filesystem input binding is unsupported on this host")
    def test_seeded_malformed_selected_input_fuzz_stays_uncommitted(self):
        rng = random.Random(21367)
        # 3 resources x 16 cases. Start with invalid UTF8 to make every generated
        # case malformed, then vary payload bytes/length within the input budget.
        for index in range(3):
            original = self.paths[index].read_bytes()
            for case in range(16):
                raw = b"\xff" + rng.randbytes(rng.randrange(128))
                self.paths[index].write_bytes(raw)
                with self.subTest(input=index, case=case), contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as raised:
                    cli.main(self._argv(self._flags(self.paths)))
                self.assertEqual(raised.exception.code, 1)
                self.assertEqual(list(self.runs.iterdir()), [])
            self.paths[index].write_bytes(original)


    def test_resume_presence_empty_and_duplicate_controls_before_checkpoint_reads(self):
        for mask in range(1, 7):
            values = [str(p) if mask & (1 << index) else None for index, p in enumerate(self.paths)]
            with self.subTest(mask=mask), patch.object(cli, "_read_bounded", side_effect=AssertionError("must not read")):
                self._refuse(self._flags(values), "must be supplied together", mode="resume")
        for index, flag in enumerate(("--dataset-file", "--config-file", "--graph-file")):
            values = [str(p) for p in self.paths]
            values[index] = ""
            with self.subTest(empty=index):
                self._refuse(self._flags(values), "must not be empty", mode="resume")
            with self.subTest(duplicate=index):
                self._refuse([*self._flags(self.paths), flag, str(self.paths[index])], "may be supplied only once", 2, mode="resume")

    def test_seeded_path_mapping_preserves_each_logical_selection(self):
        rng = random.Random(2136701)
        alphabet = "abcdef0123 _-é"
        for case in range(128):
            values = [str(self.root / ("selected-" + "".join(rng.choice(alphabet) for _ in range(rng.randrange(1, 48))))) for _ in range(3)]
            with self.subTest(case=case), patch.object(cli, "_read_bounded", side_effect=AssertionError("selector must be pure")):
                self.assertEqual(cli._training_paths(self._args(values)), tuple(Path(p) for p in values))

    @unittest.skipUnless(_has_posix_pinned_filesystem(), "filesystem input binding is unsupported on this host")
    def test_selected_semantic_mutants_reach_existing_input_observer(self):
        # Decoder, fixed task, graph and config checks each receive admitted
        # selected bytes. These are semantic controls, unlike old unknown flags.
        variants = [(0, b"{}\n", "dataset"), (1, b"{}", "config"), (2, b"{}", "graph"),
                    (1, b'{"learning_rate":NaN}', "non-standard JSON number"), (2, b"\xff", "utf-8")]
        for index, raw, marker in variants:
            originals = [path.read_bytes() for path in self.paths]
            self.paths[index].write_bytes(raw)
            if index == 2:
                # Bind the changed graph's digest so this control reaches graph
                # parsing, rather than stopping at the earlier config crosslink.
                config = json.loads(originals[1])
                config["graph_sha256"] = hashlib.sha256(raw).hexdigest()
                self.paths[1].write_bytes(core.compact_bytes(config))
            with self.subTest(input=index, marker=marker):
                self._refuse(self._flags(self.paths), marker)
            for path, original in zip(self.paths, originals, strict=True):
                path.write_bytes(original)
