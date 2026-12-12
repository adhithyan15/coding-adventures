"""Tests for fresh-output and exact committed-manifest qualification."""
from __future__ import annotations

import base64
import contextlib
import importlib.util
import io
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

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

    @classmethod
    def setUpClass(cls) -> None:
        cls.rust_root = SCRIPT.resolve().parents[1] / "packages" / "rust"
        code, stdout, stderr, launch_error, timed_out = GATE.run_command(
            [
                "cargo",
                "test",
                "--no-run",
                "--locked",
                "--message-format=json",
                "-p",
                "board-vm-protocol",
                "--test",
                "warrant_evidence",
            ],
            timeout=300,
            cwd=str(cls.rust_root),
            env=os.environ.copy(),
        )
        if launch_error is not None or timed_out or code != 0:
            failure = launch_error or ("timeout" if timed_out else f"exit={code}")
            raise RuntimeError(
                f"could not build the small no-fuzz CRC evidence target: "
                f"{failure}\n{stdout}\n{stderr}"
            )
        executable = None
        for line in stdout.splitlines():
            try:
                message = json.loads(line)
            except json.JSONDecodeError:
                continue
            target = message.get("target", {})
            if message.get("reason") == "compiler-artifact" and target.get("name") == "warrant_evidence":
                executable = message.get("executable")
        if not executable:
            raise RuntimeError(f"Cargo did not report the CRC evidence executable:\n{stdout}\n{stderr}")
        cls.evidence_executable = executable

    def run_evidence_binary(self, output: Path) -> tuple[int, str, str, str | None, bool]:
        env = os.environ.copy()
        for name in ("WARRANT_EVIDENCE_FAULT", "WARRANT_EVIDENCE_FILTER", "WARRANT_EVIDENCE_ATTACK"):
            env.pop(name, None)
        env["WARRANT_EVIDENCE_OUT"] = str(output)
        return GATE.run_command(
            [self.evidence_executable],
            timeout=30,
            cwd=str(self.rust_root),
            env=env,
        )

    def assert_full_passing_tap(self, stdout: str) -> None:
        lines = stdout.splitlines()
        self.assertGreaterEqual(len(lines), 4)
        self.assertEqual(lines[0], "TAP version 14")
        plan = next((line for line in lines if line.startswith("1..")), None)
        self.assertEqual(plan, "1..6")
        points = [line for line in lines if line.startswith(("ok ", "not ok "))]
        self.assertEqual(len(points), 6)
        self.assertTrue(all(line.startswith("ok ") for line in points), points)
        point_ids = {line.split(" - ", 1)[1].split(" #", 1)[0] for line in points}
        self.assertEqual(
            point_ids,
            {
                "warrant/board_vm_protocol/negctl/table/crc16_ccitt_false/flip-result-bit",
                "warrant/board_vm_protocol/lemma/crc_model_step_forms_agree",
                "warrant/board_vm_protocol/table/crc16_singletons",
                "warrant/board_vm_protocol/negctl/example/crc16_ccitt_false/flip-result-bit",
                "warrant/board_vm_protocol/example/crc16_check",
                "warrant/board_vm_protocol/example/crc16_empty",
            },
        )

    def assert_write_failure(self, output: Path, sentinel: Path) -> None:
        code, stdout, stderr, launch_error, timed_out = self.run_evidence_binary(output)
        self.assertIsNone(launch_error)
        self.assertFalse(timed_out)
        self.assertEqual(code, 1, f"stdout={stdout!r}, stderr={stderr!r}")
        self.assert_full_passing_tap(stdout)
        self.assertEqual(stderr, "warrant: cannot write evidence manifest\n")
        self.assertEqual(sentinel.read_bytes(), b"preserve this output\n")

    def test_generated_binary_fails_when_output_is_a_directory(self) -> None:
        with tempfile.TemporaryDirectory(prefix="board-vm-manifest-dir-") as parent:
            output = Path(parent) / "manifest.json"
            output.mkdir()
            sentinel = output / "keep.txt"
            sentinel.write_bytes(b"preserve this output\n")
            self.assert_write_failure(output, sentinel)

    def test_generated_binary_fails_when_output_parent_is_a_regular_file(self) -> None:
        with tempfile.TemporaryDirectory(prefix="board-vm-manifest-parent-") as parent:
            sentinel = Path(parent) / "not-a-directory"
            sentinel.write_bytes(b"preserve this output\n")
            output = sentinel / "manifest.json"
            self.assert_write_failure(output, sentinel)

    def test_symlinked_temp_parent_is_canonicalized_before_child_write(self) -> None:
        expected = b'{"schema":"canonical-temp"}\n'
        encoded = base64.b64encode(expected).decode("ascii")
        code = (
            "import base64,os,pathlib,sys; "
            "p=pathlib.Path(os.environ['WARRANT_EVIDENCE_OUT']); "
            "sys.exit(9) if p.parent.resolve(strict=True) != p.parent else None; "
            "p.write_bytes(base64.b64decode(" + repr(encoded) + "))"
        )
        with tempfile.TemporaryDirectory(prefix="board-vm-temp-parent-") as parent:
            real_parent = Path(parent)
            linked_parent = real_parent / "linked-temp"
            try:
                linked_parent.symlink_to(real_parent, target_is_directory=True)
            except (NotImplementedError, OSError) as error:
                self.skipTest(f"directory symlinks unavailable on this host: {error}")
            ok, detail = GATE.fresh_manifest_run(
                expected,
                self.child(code),
                Path.cwd(),
                temp_parent=linked_parent,
            )
            self.assertEqual(list(real_parent.iterdir()), [linked_parent])
        self.assertTrue(ok, detail)
        self.assertIn("byte-for-byte", detail)

    def test_default_system_temp_parent_is_canonicalized_before_child_write(self) -> None:
        expected = b'{"schema":"canonical-system-temp"}\n'
        encoded = base64.b64encode(expected).decode("ascii")
        code = (
            "import base64,os,pathlib,sys; "
            "p=pathlib.Path(os.environ['WARRANT_EVIDENCE_OUT']); "
            "sys.exit(9) if p.parent.resolve(strict=True) != p.parent else None; "
            "p.write_bytes(base64.b64decode(" + repr(encoded) + "))"
        )
        with tempfile.TemporaryDirectory(prefix="board-vm-system-temp-") as parent:
            real_parent = Path(parent)
            linked_parent = real_parent / "system-temp-link"
            try:
                linked_parent.symlink_to(real_parent, target_is_directory=True)
            except (NotImplementedError, OSError) as error:
                self.skipTest(f"directory symlinks unavailable on this host: {error}")
            with patch.object(GATE.tempfile, "gettempdir", return_value=str(linked_parent)):
                ok, detail = GATE.fresh_manifest_run(expected, self.child(code), Path.cwd())
            self.assertEqual(list(real_parent.iterdir()), [linked_parent])
        self.assertTrue(ok, detail)
        self.assertIn("byte-for-byte", detail)

    def test_invalid_temp_parent_fails_without_launching_child(self) -> None:
        with tempfile.TemporaryDirectory(prefix="board-vm-invalid-temp-") as parent:
            root = Path(parent)
            not_a_directory = root / "file"
            not_a_directory.write_text("parent must be a directory")
            cases = (
                (root / "missing", "cannot create, read, or clean fresh evidence output"),
                (not_a_directory, "temporary parent is not an existing directory"),
            )
            for candidate, diagnostic in cases:
                runner = unittest.mock.Mock()
                with self.subTest(candidate=candidate):
                    ok, detail = GATE.fresh_manifest_run(
                        b"baseline",
                        ["must-not-run"],
                        Path.cwd(),
                        temp_parent=candidate,
                        runner=runner,
                    )
                self.assertFalse(ok)
                self.assertIn(diagnostic, detail)
                runner.assert_not_called()
            self.assertEqual(list(root.iterdir()), [not_a_directory])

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
