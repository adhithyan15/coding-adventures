"""Harmless fixed callbacks remain finite unauthenticated diagnostics."""

from __future__ import annotations

import contextlib
import copy
import hashlib
import io
import json
import runpy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_driver_probe as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_linker_probe import ELF
from ver35_process import ToolResult

compiler = probe.compiler
MARKER = b"ver35-fixed-driver-observation-v1\n4\n"
TOOL = "/opt/rust/lib/librustc_driver-62d0ff9ea62999cc.so"
RUNTIME = {TOOL.lstrip("/"): b"inert trusted compiler runtime"}
TOOLS = {TOOL: {"sha256": hashlib.sha256(RUNTIME[TOOL.lstrip("/")]).hexdigest(),
                "length": len(RUNTIME[TOOL.lstrip("/")])}}


class ProbeDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        args = argv[2:]
        if args[0] == "run" and self.failure not in ("run", "export-status", "framing"):
            self.calls.append((argv, kwargs))
            case = args[args.index("--name") + 1].removeprefix(self.name + "-")
            if case == "fixed-driver-valid":
                artifact = b"" if self.failure == "missing-output" else MARKER.replace(b"\n4\n", b"\n5\n") if self.failure == "wrong-count" else MARKER
                output = frame(artifact=artifact)
            else:
                output = frame(1, stderr=b"unrelated failure" if self.failure == "wrong-control" else b"error[E0308]: deliberate type mismatch", artifact=b"")
            return ToolResult(0, output, b"")
        result = super().__call__(argv, **kwargs)
        if args[0] == "import":
            self.snapshots.append(dict(self.staged))
        return result


class DriverProbeTests(unittest.TestCase):
    def setUp(self):
        self.arguments = {"toolchain": "/trusted/rust", "metadata_pins": "/trusted/metadata-pins",
                          "support_pins": "/trusted/support-pins", "source_sha256": "a" * 64}
        self.built = probe.builder._states() | {"tools": copy.deepcopy(TOOLS), "cases": {
            "trusted-driver-build": compiler._case("trusted-driver-build", (0, b"", b"", ELF))}}

    def capture(self, failure=None, *, built=None, payloads=None, tools=None):
        fake = ProbeDocker(failure)
        with patch.object(probe.builder, "build_fixed_driver", return_value=self.built if built is None else built) as build, patch.object(
            compiler, "run_trusted_tool", fake
        ), patch.object(compiler, "_toolchain_bundle", side_effect=lambda *_args, **_kwargs: (
            dict(RUNTIME if payloads is None else payloads), copy.deepcopy(TOOLS if tools is None else tools)
        )) as runtime:
            result = probe.probe_fixed_driver(**self.arguments, docker="/trusted/docker")
        return result, fake, build, runtime

    def test_exact_driver_and_two_immutable_fixtures_cross_separate_roots(self):
        result, fake, build, runtime = self.capture()
        self.assertEqual(result["schema"], probe.SCHEMA)
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(result["capability_verdict"], "not-evaluated")
        self.assertEqual(result["semantic_completeness"], "not-established")
        self.assertEqual(result["build_receipt"], "not-authenticated")
        build.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        self.assertEqual(len(fake.snapshots), 2)
        for snapshot, name in zip(fake.snapshots, ("valid", "type-error")):
            self.assertEqual(snapshot["opt/rust/bin/ver35-fixed-driver"], ELF)
            self.assertEqual(snapshot["input/fixed-driver-fixture.rs"], compiler.FIXTURES[name])
            self.assertFalse(any("compiler-metadata" in key for key in snapshot))
            self.assertEqual(result["fixtures"][name]["sha256"], hashlib.sha256(compiler.FIXTURES[name]).hexdigest())
        self.assertEqual(result["driver"]["sha256"], hashlib.sha256(ELF).hexdigest())
        self.assertEqual(result["runtime"]["valid"]["cases"]["fixed-driver-valid"]["local_definition_count"], 4)
        self.assertEqual(result["runtime"]["type-error"]["cases"]["fixed-driver-type-error"]["returncode"], 1)
        self.assertEqual(runtime.call_count, 2)
        for call, name in zip(runtime.call_args_list, ("valid", "type-error")):
            self.assertEqual(call.kwargs, {"input_files": 2, "input_bytes": len(ELF) + len(compiler.FIXTURES[name])})
        self.assertEqual(result["scripts"]["build"], compiler._script("trusted-driver-build"))
        self.assertIn("LD_LIBRARY_PATH=", result["scripts"]["valid"])
        self.assertNotIn("RUSTC_BOOTSTRAP", result["scripts"]["valid"])

    def test_bad_build_streams_or_projection_refuse_before_runtime(self):
        changes = []
        for field, value in (("sha256", "b" * 64), ("length", True), ("length", 1), ("base64", "!!!")):
            built = copy.deepcopy(self.built)
            built["cases"]["trusted-driver-build"]["streams"]["artifact"][field] = value
            changes.append(built)
        changed = copy.deepcopy(self.built)
        changed["cases"]["trusted-driver-build"]["native_projection"]["needed"] = []
        changes += [changed, {}]
        for built in changes:
            with self.subTest(built=list(built)), patch.object(probe.builder, "build_fixed_driver", return_value=built), patch.object(
                compiler, "_compiler_session", side_effect=AssertionError("must not run")
            ), self.assertRaises(probe.DriverProbeError):
                probe.probe_fixed_driver(**self.arguments)
        with patch.object(probe.builder, "build_fixed_driver", side_effect=probe.builder.DriverError("fixed refusal")), self.assertRaises(probe.DriverProbeError):
            probe.probe_fixed_driver(**self.arguments)

    def test_runtime_context_drift_and_development_inputs_refuse_before_import(self):
        for tools, payloads in [({}, dict(RUNTIME)), ({TOOL: {"sha256": "b" * 64, "length": 1}}, dict(RUNTIME)),
                                (TOOLS, dict(RUNTIME) | {"opt/rust/lib/libderive_where-858f5ce2cabce2d8.so": b"inert support"})]:
            fake = ProbeDocker()
            with patch.object(probe.builder, "build_fixed_driver", return_value=self.built), patch.object(
                compiler, "run_trusted_tool", fake
            ), patch.object(compiler, "_toolchain_bundle", return_value=(payloads, tools)), self.assertRaises(probe.DriverProbeError):
                probe.probe_fixed_driver(**self.arguments, docker="/trusted/docker")
            self.assertFalse(any(args[2] == "import" for args, _ in fake.calls))

    def test_staging_collisions_and_ordinary_budgets_refuse(self):
        for payloads, files, size in [(dict(RUNTIME) | {"input/fixed-driver-fixture.rs": b"collision"}, 256, compiler.MAX_BUNDLE),
                                       (dict(RUNTIME), 1, compiler.MAX_BUNDLE), (dict(RUNTIME), 256, 1)]:
            with patch.object(compiler, "MAX_FILES", files), patch.object(compiler, "MAX_BUNDLE", size), self.assertRaises(probe.DriverProbeError):
                self.capture(payloads=payloads)

    def test_individually_matched_but_different_runtime_tool_sets_refuse(self):
        other = "/lib/x86_64-linux-gnu/libc.so.6"
        payload = b"inert second trusted runtime subset"
        identity = {"sha256": hashlib.sha256(payload).hexdigest(), "length": len(payload)}
        built = copy.deepcopy(self.built)
        built["tools"][other] = identity
        selections = iter(((dict(RUNTIME), copy.deepcopy(TOOLS)), ({other.lstrip("/"): payload}, {other: identity})))
        fake = ProbeDocker()
        with patch.object(probe.builder, "build_fixed_driver", return_value=built), patch.object(
            compiler, "run_trusted_tool", fake
        ), patch.object(compiler, "_toolchain_bundle", side_effect=lambda *_args, **_kwargs: next(selections)), self.assertRaises(probe.DriverProbeError):
            probe.probe_fixed_driver(**self.arguments, docker="/trusted/docker")
        self.assertEqual(len(fake.snapshots), 2)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_fixed_native_command_has_no_build_features_or_caller_arguments(self):
        for case in ("fixed-driver-valid", "fixed-driver-type-error"):
            self.assertEqual(compiler._profile_argv(case), ("/opt/rust/bin/ver35-fixed-driver",))
            with self.assertRaises(compiler.CompilerError):
                compiler._rustc_argv(case)
            script = compiler._script(case)
            self.assertIn("/usr/bin/env LD_LIBRARY_PATH=/opt/rust/lib:/opt/rust/lib/rustlib/x86_64-unknown-linux-gnu/lib /opt/rust/bin/ver35-fixed-driver >", script)
            self.assertNotIn("RUSTC_BOOTSTRAP", script)
            self.assertNotIn("--extern", script)
            self.assertEqual(compiler._frame_limits(case), (1024 * 1024, 512 * 1024))
        with self.assertRaises(TypeError):
            probe.probe_fixed_driver(**self.arguments, source_override=b"outside")

    def test_callback_format_count_and_specific_refusal_are_bounded(self):
        compiler._case("fixed-driver-valid", (0, b"", b"", MARKER))
        for payload in (b"", MARKER[:-1], MARKER + b"extra\n", MARKER.replace(b"\n4\n", b"\n04\n"),
                        MARKER.replace(b"\n4\n", b"\n0\n"), MARKER.replace(b"\n4\n", b"\n4097\n"), b"\xff"):
            with self.subTest(payload=payload), self.assertRaises(compiler.CompilerError):
                compiler._case("fixed-driver-valid", (0, b"", b"", payload))
        for record in ((1, b"", b"", MARKER), (0, b"noise", b"", MARKER), (0, b"", b"noise", MARKER)):
            with self.assertRaises(compiler.CompilerError):
                compiler._case("fixed-driver-valid", record)
        for record in ((139, b"", b"error[E0308]", b""), (1, b"", b"unrelated failure", b""),
                       (1, b"", b"error[E0308]", MARKER)):
            with self.assertRaises(compiler.CompilerError):
                compiler._case("fixed-driver-type-error", record)

    def test_missing_or_wrong_callback_never_reaches_the_negative_case(self):
        for failure in ("missing-output", "wrong-count"):
            fake = ProbeDocker(failure)
            with patch.object(probe.builder, "build_fixed_driver", return_value=self.built), patch.object(
                compiler, "run_trusted_tool", fake
            ), patch.object(compiler, "_toolchain_bundle", return_value=(dict(RUNTIME), copy.deepcopy(TOOLS))), self.assertRaises(probe.DriverProbeError):
                probe.probe_fixed_driver(**self.arguments, docker="/trusted/docker")
            self.assertEqual(sum(args[2] == "run" for args, _ in fake.calls), 1)
            self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_runtime_failures_and_teardown_refuse(self):
        for failure in ("run", "export-status", "framing", "wrong-control", "remaining", "identity", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.DriverProbeError):
                self.capture(failure)

    def test_cli_only_emits_unqualified_diagnostics_and_fixed_refusals(self):
        args = []
        for name, value in self.arguments.items():
            args += ["--" + name.replace("_", "-"), value]
        output = io.StringIO()
        with patch.object(probe, "probe_fixed_driver", side_effect=probe.DriverProbeError("fixed refusal")), contextlib.redirect_stdout(output):
            self.assertEqual(probe.main(args), 1)
        self.assertEqual(json.loads(output.getvalue())["semantic_completeness"], "not-established")
        self.assertNotIn("/trusted", output.getvalue())
        with patch.object(probe, "probe_fixed_driver", return_value={"diagnostic_only": True}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(probe.main(args), 0)
        with patch.object(sys, "argv", [probe.__file__, *args[:-1], "invalid"]), contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as error:
            runpy.run_path(probe.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
