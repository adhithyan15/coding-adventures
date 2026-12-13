"""Inert profiles and ELF data exercise capture, never native profile parsing."""

from __future__ import annotations

import base64
import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_definition_coverage as coverage
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_definition_probe import inventory
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_linker_probe import ELF
from ver35_process import ToolResult

compiler = coverage.compiler
OPAQUE = b"\x00inert raw profile\xff\n"
INSTRUMENTED = ELF + b"inert separate build identity"


def ordinary(name):
    return {"valid": (0, b"", b"", inventory()),
            "unsupported": (3, b"", coverage.production.UNSUPPORTED, b""),
            "type-error": (1, b"", b"error[E0308]: deliberate mismatch", b""),
            "argument-error": (4, b"", b"ver35 definition producer refused\n", b"")}[name]


def instrumented_frame(values, profile=OPAQUE):
    status, *streams = values
    return (b"ver35-instrumented-native-frame-v1\n" + str(status).encode() + b"\n"
            + b"\n".join(base64.b64encode(raw) for raw in (*streams, profile)) + b"\n")


class CoverageDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "export-status", "framing"):
            self.calls.append((argv, kwargs))
            name = argv[argv.index("--name")+1].removeprefix(self.name + "-definition-driver-")
            values = ordinary(name)
            if self.failure == "wrong-control":
                values = (139, b"", b"unrelated failure", b"")
            if self.failure == "output-drift":
                values = (1, b"", b"error[E0308]: changed diagnostic", b"")
            raw = b"" if self.failure == "missing-profile" else OPAQUE
            output = instrumented_frame(values, raw)
            if self.failure == "ordinary-frame":
                output = frame(*values)
            return ToolResult(0, output, b"")
        result = super().__call__(argv, **kwargs)
        if argv[2] == "import":
            self.snapshots.append(dict(self.staged))
        return result


class DefinitionCoverageTests(unittest.TestCase):
    def setUp(self):
        self.arguments = {"toolchain": "/trusted", "metadata_pins": "/pins", "support_pins": "/support", "source_sha256": "a"*64}
        shared = {"tools": copy.deepcopy(TOOLS), "source": {"length": 3, "sha256": "a"*64},
                  "metadata": {"inert": "metadata"}, "support": {"inert": "support"}, "llvm_linker_input": {"inert": "linker"}}
        self.production_build = shared | coverage.builder._states("definitions") | {"cases": {
            "trusted-definition-driver-build": compiler._case("trusted-definition-driver-build", (0, b"", b"", ELF))}}
        self.built = copy.deepcopy(shared) | coverage.builder._states("definitions-coverage") | {"cases": {
            coverage.BUILD: compiler._case(coverage.BUILD, (0, b"", b"", INSTRUMENTED))}}
        self.reference = {"build": self.production_build, "driver": coverage._identity(ELF), "runtime": {}}
        for name in coverage.production.FIXTURES:
            case = "definition-driver-" + name
            self.reference["runtime"][name] = {"tools": copy.deepcopy(TOOLS), "cases": {case: compiler._case(case, ordinary(name))},
                                               "invocations": {case: list(compiler._profile_argv(case))}}

    def capture(self, failure=None):
        fake = CoverageDocker(failure)
        with patch.object(coverage.production, "probe_definition_driver", return_value=self.reference), patch.object(
            coverage.builder, "build_definition_coverage_driver", return_value=self.built
        ), patch.object(compiler, "run_trusted_tool", fake), patch.object(
            compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))
        ):
            result = coverage.probe_definition_coverage(**self.arguments, docker="/trusted/docker")
        return result, fake

    def test_owned_distinct_artifacts_and_four_fixed_inputs_with_separate_opaque_profiles(self):
        result, fake = self.capture()
        self.assertEqual(len(fake.snapshots), 4)
        self.assertEqual(result["driver"], coverage._identity(INSTRUMENTED))
        self.assertEqual(result["measurement_status"], "not-measured")
        self.assertEqual(result["production_artifact_coverage"], "not-established")
        self.assertEqual(result["eligibility"], "not-evaluated")
        for snapshot, (name, source) in zip(fake.snapshots, coverage.production.FIXTURES.items(), strict=True):
            self.assertEqual(snapshot["opt/rust/bin/ver35-definition-driver"], INSTRUMENTED)
            self.assertEqual(snapshot["input/definition-fixture.rs"], source)
            case = "definition-driver-" + name
            runtime = result["runtime"][name]
            self.assertEqual(runtime["schema"], "ver35-instrumented-definition-session-v1")
            self.assertEqual(runtime["capture_mode"], "definition-coverage")
            self.assertEqual(runtime["cases"], self.reference["runtime"][name]["cases"])
            profile = runtime["coverage_profiles"][case]
            self.assertEqual(coverage._stream(profile["raw_profile"], 512*1024), OPAQUE)
            self.assertEqual(profile["diagnostic"]["profile_format"], "not-validated")
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 4)
        for argv, kwargs in fake.calls:
            if argv[2] == "run":
                self.assertEqual(kwargs["max_output"], 2*1024*1024)
                self.assertIn("--read-only", argv)
                self.assertIn("none", argv)
                self.assertIn("65534:65534", argv)
                self.assertNotIn("--mount", argv)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_capture_selector_and_nonfixed_profiles_refuse_before_tools(self):
        invalid = [(None, ("definition-driver-valid",)), (True, ("definition-driver-valid",)),
                   ("other", ("definition-driver-valid",)), ("definition-coverage", ("definition-driver-installed",)),
                   ("definition-coverage", (coverage.BUILD,)), ("definition-coverage", ("use-valid",)),
                   ("definition-coverage", ("definition-driver-valid", "valid"))]
        with patch.object(compiler, "run_trusted_tool", side_effect=AssertionError("before host")):
            for capture, profiles in invalid:
                with self.subTest(capture=capture, profiles=profiles), self.assertRaises(compiler.CompilerError):
                    compiler._compiler_session("/trusted", lambda *_: self.fail("before bundle"), profiles,
                                               capture=capture, docker="/trusted/docker")
        with self.assertRaises(TypeError):
            coverage.probe_definition_coverage(**self.arguments, native_override=INSTRUMENTED)

    def test_command_local_environment_and_legacy_script_bytes_stay_identical(self):
        for case in compiler.PROFILES:
            script = compiler._script(case)
            self.assertEqual(script, compiler._script(case, capture="standard"))
            self.assertNotIn("LLVM_PROFILE_FILE", script)
            self.assertIn("ver35-compiler-fixture-v1", script)
            if case not in compiler.COVERAGE_RUNS:
                with self.assertRaises(compiler.CompilerError):
                    compiler._script(case, capture="definition-coverage")
        for case in compiler.COVERAGE_RUNS:
            old = compiler._script(case)
            new = compiler._script(case, capture="definition-coverage")
            expected = old.replace("/usr/bin/env ", "/usr/bin/env LLVM_PROFILE_FILE=/out/native.profraw ", 1).replace(
                "ver35-compiler-fixture-v1", "ver35-instrumented-native-frame-v1"
            ) + "[ -s /out/native.profraw ] || exit 125\n/usr/bin/base64 -w 0 /out/native.profraw || exit 125\nprintf '\\n' || exit 125\n"
            self.assertEqual(new, expected)
            self.assertEqual(new.count("LLVM_PROFILE_FILE"), 1)
            self.assertNotIn("RUSTC_BOOTSTRAP", new)
            self.assertNotIn("export ", new)
            normal = compiler._arguments("fixed-name", "fixed-image", case)
            changed = compiler._arguments("fixed-name", "fixed-image", case, capture="definition-coverage")
            self.assertEqual(normal[:-1], changed[:-1])
            self.assertEqual(compiler._frame_limits(case), (1024*1024, 512*1024))

    def test_build_roles_raw_bytes_projections_and_all_context_fields_refuse_drift(self):
        original = copy.deepcopy(self.built)
        for key in ("source", "metadata", "support", "tools", "llvm_linker_input", "schema", "driver_kind", "cases"):
            self.built = copy.deepcopy(original)
            self.built[key] = {} if type(original[key]) is dict else "other"
            with self.subTest(key=key), self.assertRaises(coverage.DefinitionCoverageError):
                self.capture()
        self.built = copy.deepcopy(original)
        self.built["source"]["sha256"] = "b"*64
        with self.assertRaises(coverage.DefinitionCoverageError):
            self.capture()
        for stream in ({"base64": "!!!"}, {"sha256": "b"*64}):
            self.built = copy.deepcopy(original)
            self.built["cases"][coverage.BUILD]["streams"]["artifact"].update(stream)
            with self.assertRaises(coverage.DefinitionCoverageError):
                self.capture()
        for raw in (ELF, b"not ELF"):
            self.built = copy.deepcopy(original)
            self.built["cases"][coverage.BUILD]["streams"]["artifact"] = coverage._identity(raw) | {
                "base64": base64.b64encode(raw).decode("ascii")}
            if raw == ELF:
                self.built["cases"][coverage.BUILD]["native_projection"] = self.production_build["cases"]["trusted-definition-driver-build"]["native_projection"]
            with self.assertRaises(coverage.DefinitionCoverageError):
                self.capture()
        self.built = copy.deepcopy(original)
        self.built["cases"][coverage.BUILD]["native_projection"]["length"] = 1
        with self.assertRaises(coverage.DefinitionCoverageError):
            self.capture()
        self.built = copy.deepcopy(original)
        self.reference["driver"]["sha256"] = "b"*64
        with self.assertRaises(coverage.DefinitionCoverageError):
            self.capture()

    def test_runtime_tools_commands_and_finite_outputs_cannot_inherit_production_result(self):
        for field in ("tools", "invocations", "cases"):
            saved = self.reference["runtime"]["valid"][field]
            self.reference["runtime"]["valid"][field] = {}
            with self.subTest(field=field), self.assertRaises(coverage.DefinitionCoverageError):
                self.capture()
            self.reference["runtime"]["valid"][field] = saved
        # A changed E0308 diagnostic still passes the finite negative classifier;
        # correspondence requires its original exact bytes too.
        with self.assertRaises(coverage.DefinitionCoverageError):
            self.capture("output-drift")

    def test_profile_transport_classifier_tool_and_cleanup_errors_never_become_measurements(self):
        for failure in ("missing-profile", "ordinary-frame", "wrong-control", "run", "framing", "export-status",
                        "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(coverage.DefinitionCoverageError):
                self.capture(failure)
        for entry, error in ((coverage.production, coverage.production.DefinitionProbeError), (coverage.builder, coverage.builder.DriverError)):
            name = "probe_definition_driver" if entry is coverage.production else "build_definition_coverage_driver"
            with patch.object(entry, name, side_effect=error("fixed")), self.assertRaises(coverage.DefinitionCoverageError):
                coverage.probe_definition_coverage(**self.arguments)

    def test_parser_and_classifier_failure_still_remove_owned_image_and_container(self):
        for failure in ("missing-profile", "wrong-control"):
            fake = CoverageDocker(failure)
            with patch.object(compiler, "run_trusted_tool", fake), self.assertRaises(compiler.CompilerError):
                compiler._compiler_session("/trusted", lambda *_: (dict(RUNTIME), copy.deepcopy(TOOLS)),
                                           ("definition-driver-valid",), docker="/trusted/docker", capture="definition-coverage")
            self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])
            self.assertTrue(any(argv[2:4] == ["rm", "-f"] for argv, _ in fake.calls))


if __name__ == "__main__":
    unittest.main()
