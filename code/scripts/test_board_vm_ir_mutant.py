"""Bounded regression tests for the real IR mutation controls."""
from __future__ import annotations
import contextlib
import hashlib
import io
import importlib.util
import json
import sys
import tempfile
import unittest
from contextlib import contextmanager
from pathlib import Path
from unittest.mock import patch
SCRIPT = Path(__file__).with_name("check_board_vm_ir_mutant.py")
SPEC = importlib.util.spec_from_file_location("ir_mutant_gate", SCRIPT)
assert SPEC and SPEC.loader
GATE = importlib.util.module_from_spec(SPEC); SPEC.loader.exec_module(GATE)
class IRMutantTests(unittest.TestCase):
    @property
    def crate(self):
        return Path(__file__).resolve().parents[1] / "packages/rust/board-vm-ir"

    def fake_run_one(self, runner, *, mutator=GATE.mutate_wide, required=(GATE.WIDE_ID, GATE.CALL_U16_ID), expected_failure_id=GATE.WIDE_ID, table_failure_id=GATE.CALL_U16_ID):
        with patch.object(GATE, "run_command", side_effect=runner):
            return GATE.run_one(
                self.crate,
                temp_parent=None,
                name="fake-runner-control",
                mutator=mutator,
                required=required,
                expected_failure_id=expected_failure_id,
                table_failure_id=table_failure_id,
            )

    def valid_manifest(self, argv, env, required):
        manifest_path = Path(argv[argv.index("--manifest-path") + 1])
        mutant = manifest_path.parent
        repo = self.crate.parents[3]
        manifest = GATE._committed_manifest(repo, GATE.MANIFEST_REL)
        manifest["source_sha256"] = GATE.source_sha256(mutant / "src")
        manifest["spec_sha256"] = hashlib.sha256((repo / GATE.SPEC_REL).read_bytes()).hexdigest()
        for test_id in required:
            row = GATE._row(manifest, test_id)
            if row is not None:
                row["verdict"] = "fail"
                if test_id == GATE.CALL_U16_ID:
                    row["failed_rows"] = 65280
        Path(env["WARRANT_EVIDENCE_OUT"]).write_text(json.dumps(manifest), encoding="utf-8")
        return manifest

    def test_source_mutators_require_single_real_anchors(self):
        source = "pub fn called_capability(op: Op) -> Option<u16> { match op {\n        Op::CallU16(id) => Some(id),\n        _ => None,\n    } }"
        self.assertIn("Some(id as u8 as u16)", GATE.mutate_wide(source))
        self.assertIn("Op::Halt => Some(0)", GATE.mutate_halt(source))
        for mutate in (GATE.mutate_wide, GATE.mutate_halt):
            with self.assertRaises(ValueError): mutate("no production anchor")
    def test_strict_tap_requires_complete_named_point_and_rejects_signal(self):
        complete = "1..2\nnot ok 1 - warrant/board_vm_ir/example/wide_call\nnot ok 2 - warrant/board_vm_ir/table/call_u16\n"
        self.assertEqual(GATE.semantic_problems(101, complete, "", GATE.WIDE_ID, GATE.CALL_U16_ID), [])
        partial = "1..2\nnot ok 1 - warrant/board_vm_ir/example/wide_call\n"
        self.assertTrue(GATE.semantic_problems(101, partial, "", GATE.WIDE_ID, GATE.CALL_U16_ID))
        self.assertTrue(GATE.semantic_problems(-11, complete, "", GATE.WIDE_ID, GATE.CALL_U16_ID))
        self.assertTrue(GATE.semantic_problems(0, complete, "", GATE.WIDE_ID, GATE.CALL_U16_ID))
    def test_call_u16_receipt_rejects_changed_pin_and_failed_row_count(self):
        receipt = {
            "verdict": "fail", "cases": 65536, "rows_pinned": 65536,
            "table_sha256": GATE.APPROVED_U16_TABLE_SHA256, "failed_rows": 65280,
        }
        self.assertEqual(GATE.call_u16_table_problems(receipt), [])
        for field, value in (("verdict", "pass"), ("table_sha256", "0" * 64), ("rows_pinned", 65535), ("failed_rows", 65279)):
            with self.subTest(field=field):
                mutated = dict(receipt, **{field: value})
                self.assertTrue(GATE.call_u16_table_problems(mutated))
    def test_both_real_mutants_are_detected(self):
        with tempfile.TemporaryDirectory(prefix="board-vm-ir-temp-alias-") as temporary:
            base = Path(temporary).resolve(strict=True)
            real_parent = base / "real"
            real_parent.mkdir()
            alias = base / "alias"
            try:
                alias.symlink_to(real_parent, target_is_directory=True)
            except OSError:
                alias = None
            tempdir_patch = (
                patch.object(GATE.tempfile, "tempdir", str(alias))
                if alias is not None
                else contextlib.nullcontext()
            )
            with tempdir_patch:
                with patch.object(sys, "argv", [str(SCRIPT), "--check"]):
                    with contextlib.redirect_stdout(io.StringIO()) as output:
                        self.assertEqual(GATE.main(), 0)
        self.assertIn("call_u16", output.getvalue())
        self.assertIn("none_halt", output.getvalue())
    def test_cli_requires_the_bounded_check_flag(self):
        with patch.object(sys, "argv", [str(SCRIPT)]):
            with self.assertRaises(SystemExit) as error:
                GATE.main()
        self.assertEqual(error.exception.code, 2)
    def test_run_all_stops_when_a_real_mutant_is_not_confirmed(self):
        with patch.object(GATE, "run_one", return_value=(False, "incomplete mutant evidence")) as run_one:
            ok, detail = GATE.run_all(Path("unused-crate"))
        self.assertFalse(ok)
        self.assertEqual(detail, "incomplete mutant evidence")
        run_one.assert_called_once()
    def test_run_one_refuses_a_clean_source_digest_different_from_head(self):
        with patch.object(GATE, "_committed_manifest", return_value={"source_sha256": "0" * 64}):
            ok, detail = GATE.run_one(
                self.crate,
                temp_parent=None,
                name="stale-head-source",
                mutator=GATE.mutate_halt,
                required=(GATE.HALT_ID,),
                expected_failure_id=GATE.HALT_ID,
            )
        self.assertFalse(ok)
        self.assertIn("working IR source differs from committed baseline", detail)

    def test_run_one_rejects_a_noop_mutator_and_a_stale_spec_pin(self):
        unused_runner = lambda *args, **kwargs: self.fail("no-op mutation must be rejected before cargo")
        ok, detail = self.fake_run_one(unused_runner, mutator=lambda source: source)
        self.assertFalse(ok)
        self.assertIn("source mutation did not change", detail)

        baseline = GATE._committed_manifest(self.crate.parents[3], GATE.MANIFEST_REL)
        baseline["spec_sha256"] = "0" * 64
        with patch.object(GATE, "_committed_manifest", return_value=baseline):
            ok, detail = GATE.run_one(
                self.crate,
                temp_parent=None,
                name="stale-spec-pin",
                mutator=GATE.mutate_wide,
                required=(GATE.WIDE_ID,),
                expected_failure_id=GATE.WIDE_ID,
            )
        self.assertFalse(ok)
        self.assertIn("manifest is stale against Warrant bytes", detail)

    def test_run_one_refuses_a_preexisting_output_manifest(self):
        original_tempdir = tempfile.TemporaryDirectory

        @contextmanager
        def tempdir_with_stale_output(*args, **kwargs):
            with original_tempdir(*args, **kwargs) as directory:
                (Path(directory) / "mutant-test-manifest.json").write_text("stale", encoding="utf-8")
                yield directory

        with patch.object(GATE.tempfile, "TemporaryDirectory", side_effect=tempdir_with_stale_output):
            ok, detail = GATE.run_one(
                self.crate,
                temp_parent=None,
                name="preexisting-output",
                mutator=GATE.mutate_halt,
                required=(GATE.HALT_ID,),
                expected_failure_id=GATE.HALT_ID,
            )
        self.assertFalse(ok)
        self.assertIn("manifest was not fresh", detail)

    def test_run_one_refuses_unbounded_child_results_and_incomplete_tap(self):
        for result, expected in (
            ((-1, "", "", "cargo unavailable", False), "did not complete safely"),
            ((-9, "", "", None, True), "did not complete safely"),
            ((101, "1..2\nnot ok 1 - warrant/board_vm_ir/example/wide_call\n", "", None, False), "complete named TAP evidence"),
        ):
            with self.subTest(expected=expected):
                ok, detail = self.fake_run_one(lambda *args, _result=result, **kwargs: _result)
                self.assertFalse(ok)
                self.assertIn(expected, detail)

    def test_run_one_requires_fresh_manifest_and_pinned_mutant_rows(self):
        output_only = "1..2\nnot ok 1 - warrant/board_vm_ir/example/wide_call\nnot ok 2 - warrant/board_vm_ir/table/call_u16\n"
        ok, detail = self.fake_run_one(lambda *args, **kwargs: (101, output_only, "", None, False))
        self.assertFalse(ok)
        self.assertIn("did not create a fresh regular manifest", detail)

        def wrong_digest(argv, *, env, **kwargs):
            manifest = self.valid_manifest(argv, env, (GATE.WIDE_ID, GATE.CALL_U16_ID))
            manifest["source_sha256"] = "0" * 64
            Path(env["WARRANT_EVIDENCE_OUT"]).write_text(json.dumps(manifest), encoding="utf-8")
            return 101, output_only, "", None, False

        ok, detail = self.fake_run_one(wrong_digest)
        self.assertFalse(ok)
        self.assertIn("source digest differs", detail)

        def bad_pin(argv, *, env, **kwargs):
            manifest = self.valid_manifest(argv, env, (GATE.WIDE_ID, GATE.CALL_U16_ID))
            GATE._row(manifest, GATE.CALL_U16_ID)["table_sha256"] = "0" * 64
            Path(env["WARRANT_EVIDENCE_OUT"]).write_text(json.dumps(manifest), encoding="utf-8")
            return 101, output_only, "", None, False

        ok, detail = self.fake_run_one(bad_pin)
        self.assertFalse(ok)
        self.assertIn("wrong pinned TFV SHA-256", detail)

    def test_run_one_rejects_identity_drift_missing_rows_and_copy_errors(self):
        tap = "1..2\nnot ok 1 - warrant/board_vm_ir/example/wide_call\nnot ok 2 - warrant/board_vm_ir/table/call_u16\n"

        def wrong_identity(argv, *, env, **kwargs):
            manifest = self.valid_manifest(argv, env, (GATE.WIDE_ID, GATE.CALL_U16_ID))
            manifest["module"] = "other-module"
            Path(env["WARRANT_EVIDENCE_OUT"]).write_text(json.dumps(manifest), encoding="utf-8")
            return 101, tap, "", None, False

        ok, detail = self.fake_run_one(wrong_identity)
        self.assertFalse(ok)
        self.assertIn("changed Warrant identity field module", detail)

        def missing_row(argv, *, env, **kwargs):
            manifest = self.valid_manifest(argv, env, (GATE.WIDE_ID, GATE.CALL_U16_ID))
            manifest["tests"] = [row for row in manifest["tests"] if row["id"] != GATE.WIDE_ID]
            Path(env["WARRANT_EVIDENCE_OUT"]).write_text(json.dumps(manifest), encoding="utf-8")
            return 101, tap, "", None, False

        ok, detail = self.fake_run_one(missing_row)
        self.assertFalse(ok)
        self.assertIn("did not record required failed row", detail)

        def broken_mutator(source):
            raise ValueError("source rewrite refused")

        ok, detail = self.fake_run_one(lambda *args, **kwargs: self.fail("copy failed before child launch"), mutator=broken_mutator)
        self.assertFalse(ok)
        self.assertIn("isolated mutation run failed closed", detail)
if __name__ == "__main__": unittest.main()
