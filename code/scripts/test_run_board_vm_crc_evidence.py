"""Tests for fresh-output and exact committed-manifest qualification."""
from __future__ import annotations

import base64
import contextlib
import io
import os
import importlib.util
import sys
import tempfile
import unittest
from unittest.mock import patch
from pathlib import Path

SCRIPT = Path(__file__).with_name("run_board_vm_crc_evidence.py")
SPEC = importlib.util.spec_from_file_location("crc_evidence_gate", SCRIPT)
assert SPEC is not None and SPEC.loader is not None
GATE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(GATE)


class FreshManifestTests(unittest.TestCase):
    def child(self, code: str) -> list[str]:
        return [sys.executable, "-c", code]

    def test_child_sees_absent_path_and_fresh_exact_bytes_pass(self) -> None:
        expected = b'{"schema":"fresh-test"}\n'
        encoded = base64.b64encode(expected).decode("ascii")
        code = (
            "import base64,os,pathlib,sys; "
            "p=pathlib.Path(os.environ['WARRANT_EVIDENCE_OUT']); "
            "assert not p.exists(); p.write_bytes(base64.b64decode(" + repr(encoded) + "))"
        )
        with tempfile.TemporaryDirectory(prefix="board-vm-evidence-test-") as parent:
            ok, detail = GATE.fresh_manifest_run(
                expected, self.child(code), Path(parent), temp_parent=Path(parent)
            )
            self.assertEqual(list(Path(parent).iterdir()), [])
        self.assertTrue(ok, detail)
        self.assertIn("byte-for-byte", detail)

    def test_missing_output_fails_and_temp_directory_is_cleaned(self) -> None:
        with tempfile.TemporaryDirectory(prefix="board-vm-evidence-test-") as parent:
            ok, detail = GATE.fresh_manifest_run(
                b"expected", self.child("pass"), Path(parent), temp_parent=Path(parent)
            )
            self.assertEqual(list(Path(parent).iterdir()), [])
        self.assertFalse(ok)
        self.assertIn("did not create", detail)

    def test_mismatched_bytes_fail_even_when_child_succeeds(self) -> None:
        code = (
            "import os,pathlib; "
            "pathlib.Path(os.environ['WARRANT_EVIDENCE_OUT']).write_bytes(b'old')"
        )
        ok, detail = GATE.fresh_manifest_run(b"expected", self.child(code), Path.cwd())
        self.assertFalse(ok)
        self.assertIn("differ from the committed HEAD baseline", detail)

    def test_nonzero_child_fails_even_if_it_writes_matching_bytes(self) -> None:
        encoded = base64.b64encode(b"expected").decode("ascii")
        code = (
            "import base64,os,pathlib,sys; "
            "pathlib.Path(os.environ['WARRANT_EVIDENCE_OUT']).write_bytes(base64.b64decode(" + repr(encoded) + ")); sys.exit(4)"
        )
        ok, detail = GATE.fresh_manifest_run(b"expected", self.child(code), Path.cwd())
        self.assertFalse(ok)
        self.assertIn("exited 4", detail)

    def test_baseline_text_decode_must_be_lossless_ascii(self) -> None:
        self.assertEqual(GATE.exact_baseline_bytes('{"ok":true}\n'), b'{"ok":true}\n')
        self.assertIsNone(GATE.exact_baseline_bytes("replacement-\ufffd"))


    def test_launch_timeout_and_unexpected_existing_output_fail_closed(self) -> None:
        cases = [
            ((-1, "", "", "not found", False), "could not launch"),
            ((-9, "", "", None, True), "timed out"),
        ]
        for result, expected in cases:
            with self.subTest(expected=expected):
                ok, detail = GATE.fresh_manifest_run(
                    b"baseline", ["fake"], Path.cwd(), runner=lambda *args, _result=result, **kwargs: _result
                )
                self.assertFalse(ok)
                self.assertIn(expected, detail)

        real_tempdir = tempfile.TemporaryDirectory

        class ExistingOutput:
            def __init__(self, *, prefix, dir):
                self.temp = real_tempdir(prefix=prefix, dir=dir)

            def __enter__(self):
                self.name = self.temp.__enter__()
                (Path(self.name) / "test-manifest.json").write_bytes(b"stale")
                return self.name

            def __exit__(self, *args):
                return self.temp.__exit__(*args)

        with patch.object(GATE.tempfile, "TemporaryDirectory", ExistingOutput):
            ok, detail = GATE.fresh_manifest_run(b"baseline", ["fake"], Path.cwd())
        self.assertFalse(ok)
        self.assertIn("unexpectedly existed", detail)

    def test_symlink_output_is_rejected(self) -> None:
        def symlink_runner(argv, *, timeout, cwd, env):
            output = Path(env["WARRANT_EVIDENCE_OUT"])
            target = output.parent / "payload"
            target.write_bytes(b"expected")
            try:
                output.symlink_to(target)
            except OSError as error:
                self.skipTest(f"symlink creation unavailable on this host: {error}")
            return 0, "", "", None, False

        ok, detail = GATE.fresh_manifest_run(b"expected", ["fake"], Path.cwd(), runner=symlink_runner)
        self.assertFalse(ok)
        self.assertIn("regular fresh manifest", detail)

    def test_committed_baseline_runner_is_strict_and_bounded(self) -> None:
        with patch.object(GATE, "run_command", return_value=(0, "{\"ok\":true}\n", "", None, False)) as runner:
            baseline, error = GATE.committed_baseline(Path("repo"))
        self.assertEqual(baseline, b"{\"ok\":true}\n")
        self.assertEqual(error, "")
        args, kwargs = runner.call_args
        self.assertEqual(args[0][:2], ["git", "show"])
        self.assertEqual(kwargs["timeout"], 30)
        for result, expected in [
            ((-1, "", "", "git missing", False), "cannot read committed baseline"),
            ((-9, "", "", None, True), "timed out"),
            ((2, "", "fatal", None, False), "git show failed"),
            ((0, "bad-\ufffd", "", None, False), "strict ASCII"),
        ]:
            with self.subTest(expected=expected), patch.object(GATE, "run_command", return_value=result):
                baseline, error = GATE.committed_baseline(Path("repo"))
                self.assertIsNone(baseline)
                self.assertIn(expected, error)

    def test_normal_cli_main_path_handles_success_and_failure(self) -> None:
        with patch.object(GATE, "committed_baseline", return_value=(b"baseline", "")), patch.object(
            GATE, "fresh_manifest_run", return_value=(True, "fresh match")
        ), patch.object(sys, "argv", [str(SCRIPT)]), contextlib.redirect_stdout(io.StringIO()) as output:
            self.assertEqual(GATE.main(), 0)
        self.assertIn("fresh match", output.getvalue())
        with patch.object(GATE, "committed_baseline", return_value=(None, "baseline missing")), patch.object(
            GATE, "fresh_manifest_run"
        ) as run, patch.object(sys, "argv", [str(SCRIPT)]), contextlib.redirect_stderr(io.StringIO()) as error:
            self.assertEqual(GATE.main(), 1)
        run.assert_not_called()
        self.assertIn("baseline missing", error.getvalue())

    def test_real_normal_cli_compares_fresh_run_to_head_manifest(self) -> None:
        with patch.object(sys, "argv", [str(SCRIPT)]), contextlib.redirect_stdout(io.StringIO()) as output:
            self.assertEqual(GATE.main(), 0)
        self.assertIn("fresh run manifest matches the committed HEAD baseline", output.getvalue())

    def test_evidence_command_is_argument_vector_not_shell_text(self) -> None:
        self.assertEqual(
            GATE.evidence_argv(),
            ["cargo", "test", "--locked", "-q", "-p", "board-vm-protocol", "--test", "warrant_evidence"],
        )

    def test_package_and_manifest_are_parameterized_without_changing_crc_defaults(self) -> None:
        self.assertEqual(GATE.evidence_argv("board-vm-ir")[5], "board-vm-ir")
        with patch.object(GATE, "run_command", return_value=(0, "{\"ok\":true}\n", "", None, False)) as runner:
            baseline, error = GATE.committed_baseline(Path("repo"), "code/packages/rust/board-vm-ir/evidence/test-manifest.json")
        self.assertEqual(baseline, b"{\"ok\":true}\n")
        self.assertEqual(error, "")
        self.assertIn("HEAD:code/packages/rust/board-vm-ir/evidence/test-manifest.json", runner.call_args.args[0])


if __name__ == "__main__":
    unittest.main()
