"""Compiler-lowered text stays diagnostic; no semantic certificate is minted."""

from __future__ import annotations

import base64
import contextlib
import hashlib
import io
import json
import runpy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_export_judge as fixtures
import ver35_mir as mir
from test_ver35_compiler_probe import FakeDocker, frame
from ver35_process import ToolResult

compiler = mir.compiler
TEXT = (b"// WARNING: This output format is intended for human consumers only\n"
        b"// and is subject to change without notice. Knock yourself out.\n"
        b"fn add(_1: u32, _2: u32) -> u32 {\n    return;\n}\n")


class MirDocker(FakeDocker):
    def __init__(self, failure=None, output=None, failed_case=None):
        super().__init__(failure)
        self.output, self.failed_case = output, failed_case

    def __call__(self, argv, **kwargs):
        result = super().__call__(argv, **kwargs)
        if argv[2] == "run" and self.failure not in ("export-status", "framing"):
            case = argv[argv.index("--name") + 1].removeprefix(self.name + "-")
            output = self.output if self.output is not None and case == self.failed_case else TEXT
            return ToolResult(0, frame(artifact=output), b"")
        return result


class MirTests(unittest.TestCase):
    def setUp(self):
        self.fixture = fixtures.JudgeTests("test_real_git_and_archive_correspondence_is_not_eligibility")
        self.fixture.setUp()
        self.addCleanup(self.fixture.doCleanups)
        self.arguments = self.fixture.arguments | {"toolchain": "/trusted/toolchain"}

    def capture(self, **kwargs):
        fake = MirDocker(**kwargs)
        with patch.object(compiler, "run_trusted_tool", fake), patch.object(
            compiler, "_toolchain_bundle", return_value=({"usr/bin/env": b"inert trusted tool"}, {})
        ) as tools:
            result = mir.capture_installed_mir(**self.arguments, docker="/trusted/docker")
        return result, fake, tools

    def test_installed_capture_binds_snapshot_and_runs_fixed_positive_first(self):
        (self.fixture.repo / "code/packages/rust/wasm-leb128/src/lib.rs").write_bytes(b"inert checkout drift")
        result, fake, tools = self.capture()
        self.assertEqual(result["schema"], mir.SCHEMA)
        self.assertEqual(result["source_revision"], self.fixture.revision)
        self.assertEqual(result["source_export_correspondence"], "matched")
        for key in ("eligibility", "capability_verdict"):
            self.assertEqual(result[key], "not-evaluated")
        self.assertEqual(result["semantic_completeness"], "not-established")
        self.assertEqual(result["build_receipt"], "not-authenticated")
        self.assertEqual(list(result["cases"]), ["mir-valid", "installed-codec-mir"])
        self.assertEqual(fake.staged["input/valid.rs"], compiler.FIXTURES["valid"])
        self.assertNotIn("input/type-error.rs", fake.staged)
        for name, payload in self.fixture.members.items():
            self.assertEqual(fake.staged["input/codec/" + name], payload)
            self.assertEqual(result["installed_members"][name]["sha256"], hashlib.sha256(payload).hexdigest())
        self.assertEqual(result["declaration"], result["installed_members"]["required_capabilities.json"])
        self.assertEqual(tools.call_args.kwargs["input_files"], len(self.fixture.members) + 1)
        self.assertEqual(tools.call_args.kwargs["input_bytes"], sum(map(len, self.fixture.members.values()))
                         + len(compiler.FIXTURES["valid"]))
        for case in result["cases"].values():
            self.assertEqual(base64.b64decode(case["streams"]["artifact"]["base64"]), TEXT)
        commands = [args[2:] for args, _ in fake.calls]
        runs = [args for args in commands if args[0] == "run"]
        self.assertTrue(runs[0][runs[0].index("--name") + 1].endswith("-mir-valid"))
        self.assertTrue(runs[1][runs[1].index("--name") + 1].endswith("-installed-codec-mir"))
        self.assertEqual(commands[-1], ["image", "rm", fake.name])
        self.assertEqual(sum(args[0] == "ps" for args in commands), 2)

    def test_mir_profiles_change_only_emission_and_output_from_rlib_policy(self):
        for case, original, output in [("mir-valid", "valid", "/out/fixture.mir"),
                                       ("installed-codec-mir", "installed-codec", "/out/codec.mir")]:
            expected = ["--emit=mir" if arg == "--emit=link" else arg for arg in compiler._rustc_argv(original)]
            expected[-1] = output
            self.assertEqual(list(compiler._rustc_argv(case)), expected)
            self.assertEqual(compiler._frame_limits(case), (compiler.MAX_FRAME, compiler.MAX_CAPTURE))
            arguments = compiler._arguments("fixture", "sha256:" + "a" * 64, case)
            for flag in ("--read-only", "--cap-drop", "no-new-privileges", "-i"):
                self.assertIn(flag, arguments)
            self.assertEqual(arguments[arguments.index("--network") + 1], "none")
            self.assertNotIn("cargo", compiler._script(case))
            self.assertIn(output, compiler._script(case))
        for profile in ("mir", "arbitrary-mir", "installed-codec-mir;outside"):
            with self.assertRaises(compiler.CompilerError):
                compiler._compiler_session("/not-read", lambda *args: self.fail("must not assemble"), (profile,))

    def test_nontext_missing_oversized_and_failed_mir_refuse_without_semantic_parsing(self):
        compiler._case("mir-valid", (0, b"", b"", TEXT))
        # Even nonsense with the expected envelope is only diagnostic text.
        compiler._case("mir-valid", (0, b"", b"", TEXT + b"not a semantic proof\n"))
        for payload in (b"", b"fn add() {}\n", TEXT[:-1], TEXT + b"\x00\n", TEXT + b"\x7f\n",
                        TEXT + b"\r\n", TEXT + b"\xff\n", TEXT + b"x" * compiler.MAX_CAPTURE):
            with self.subTest(payload=repr(payload[:32])), self.assertRaises(compiler.CompilerError):
                compiler._case("installed-codec-mir", (0, b"", b"", payload))
        for status, stdout, stderr in ((1, b"", b""), (0, b"noise", b""), (0, b"", b"warning")):
            with self.assertRaises(compiler.CompilerError):
                compiler._case("mir-valid", (status, stdout, stderr, TEXT))
        for setting in ("MAX_CAPTURE", "MAX_FRAME"):
            with patch.object(compiler, setting, 1), self.assertRaises(compiler.CompilerError):
                compiler.decode_compiler_frame(frame(artifact=TEXT), profile="installed-codec-mir")

    def test_admission_drift_refuses_before_compiler_and_tools(self):
        with patch.object(compiler, "_compiler_session", side_effect=AssertionError("must not build")):
            for change in ({"package": "other"}, {"version": "0.3.0"}, {"source_revision": "bad"},
                           {"source_revision": "b" * 40}, {"artifact": None}, {"git_dir": "relative"}):
                with self.subTest(change=change), self.assertRaises(mir.MirError):
                    mir.capture_installed_mir(**(self.arguments | change))
            self.fixture.members["src/lib.rs"] += b"inert archive drift"
            self.fixture.write_artifact()
            with self.assertRaises(mir.MirError):
                mir.capture_installed_mir(**self.arguments)

    def test_no_artifact_reopen_after_admission(self):
        original = compiler._compiler_session
        archive_digest = hashlib.sha256(self.fixture.artifact.read_bytes()).hexdigest()

        def session(*args, **kwargs):
            self.fixture.artifact.write_bytes(b"inert later replacement")
            return original(*args, **kwargs)

        with patch.object(compiler, "_compiler_session", side_effect=session):
            result, fake, _ = self.capture()
        self.assertEqual(result["artifact"]["sha256"], archive_digest)
        self.assertEqual(fake.staged["input/codec/src/lib.rs"], self.fixture.members["src/lib.rs"])

    def test_failures_cleanup_and_no_second_case_without_positive_premise(self):
        for failure in ("run", "framing", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(mir.MirError):
                self.capture(failure=failure)
        fake = MirDocker(output=b"not mir", failed_case="mir-valid")
        with patch.object(compiler, "run_trusted_tool", fake), patch.object(
            compiler, "_toolchain_bundle", return_value=({}, {})
        ), self.assertRaises(mir.MirError):
            mir.capture_installed_mir(**self.arguments, docker="/trusted/docker")
        self.assertEqual(sum(args[2] == "run" for args, _ in fake.calls), 1)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_fixed_public_selftest_accepts_no_candidate_inputs(self):
        fake = MirDocker()
        with patch.object(compiler, "run_trusted_tool", fake), patch.object(
            compiler, "_compiler_bundle", return_value=({"input/valid.rs": compiler.FIXTURES["valid"]}, {})
        ):
            result = mir.probe_rust_mir("/trusted/toolchain", docker="/trusted/docker")
        self.assertEqual(set(result["cases"]), {"mir-valid"})
        self.assertEqual(result["semantic_completeness"], "not-established")
        with self.assertRaises(TypeError):
            mir.probe_rust_mir("/trusted/toolchain", source=b"not allowed")
        with patch.object(compiler, "_compiler_session", side_effect=compiler.CompilerError("inert refusal")), self.assertRaises(mir.MirError):
            mir.probe_rust_mir("/trusted/toolchain")

    def test_fixed_fixture_reservation_cannot_collide_or_bypass_limits(self):
        for payloads, files, size in [({"input/valid.rs": b"collision"}, compiler.MAX_FILES, compiler.MAX_BUNDLE),
                                       ({}, 1, compiler.MAX_BUNDLE), ({}, compiler.MAX_FILES, 1)]:
            with self.subTest(payloads=payloads), patch.object(compiler, "_toolchain_bundle", return_value=(payloads, {})), patch.object(
                compiler, "MAX_FILES", files
            ), patch.object(compiler, "MAX_BUNDLE", size), self.assertRaises(compiler.CompilerError):
                mir.installed._stage("/trusted", lambda *args: None, {"src/lib.rs": b"inert"}, include_mir_fixture=True)
        with self.assertRaises(compiler.CompilerError):
            mir.installed._stage("/not-read", lambda *args: self.fail("must not run"), {}, include_mir_fixture="yes")

    def test_cli_has_only_unqualified_refusals_and_expected_context(self):
        args = []
        for name, value in self.arguments.items():
            args += ["--" + name.replace("_", "-"), value]
        output = io.StringIO()
        with patch.object(mir, "capture_installed_mir", side_effect=mir.MirError("fixed refusal")), contextlib.redirect_stdout(output):
            self.assertEqual(mir.main(args), 1)
        self.assertNotIn(str(self.fixture.repo), output.getvalue())
        self.assertEqual(json.loads(output.getvalue())["capability_verdict"], "not-evaluated")
        with patch.object(mir, "capture_installed_mir", return_value={"diagnostic_only": True}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(mir.main(args), 0)
        with patch.object(mir, "probe_rust_mir", return_value={"diagnostic_only": True}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(mir.main(["--selftest", "--toolchain", "/trusted"]), 0)
        with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()):
            mir.main(["--toolchain", "/trusted"])
        with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()):
            mir.main(["--selftest", *args])
        with patch.object(sys, "argv", [mir.__file__, *args[:1], "unsupported", *args[2:]]), contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as error:
            runpy.run_path(mir.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
