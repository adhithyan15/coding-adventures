"""Inert profile/ELF packets test ownership and refusal; only LLVM parses live."""

from __future__ import annotations

import base64
import copy
import hashlib
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_definition_coverage as definition_fixtures
import ver35_native_coverage_probe as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_definition_coverage import INSTRUMENTED, OPAQUE
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_llvm_probe import LIBRARY, SNAPSHOT
from ver35_process import ToolResult

compiler = probe.compiler
MERGED = b"inert merged profile, not parsed by Python"
SUMMARY = b"SF:/input/definition-driver.rs\nFNF:4\nFNH:2\nBRF:0\nBRH:0\nLF:12\nLH:6\nend_of_record\n"


def stream(raw):
    return probe._identity(raw) | {"base64": base64.b64encode(raw).decode("ascii")}


class ProcessingDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            case = argv[argv.index("--name")+1].removeprefix(self.name+"-")
            if case == "llvm-profile-merge":
                output = frame(artifact=MERGED)
            elif case == "llvm-coverage-export":
                output = frame(stdout=b"bad summary" if self.failure == "summary" else SUMMARY, artifact=b"")
            else:
                refusal = compiler.LLVM_MISSING_REFUSAL if case == "llvm-profile-missing" else compiler.LLVM_MALFORMED_REFUSAL
                output = frame(1, stderr=b"unrelated error" if self.failure == "control" else refusal, artifact=b"")
            return ToolResult(0, output, b"")
        result = super().__call__(argv, **kwargs)
        if argv[2] == "import":
            self.snapshots.append(dict(self.staged))
        return result


class NativeCoverageProbeTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.source = Path(self.temp.name)/"producer.rs"
        self.raw_source = b"// retained fixed trusted producer\n"*16
        self.source.write_bytes(self.raw_source)
        self.arguments = {"toolchain": "/trusted", "metadata_pins": "/metadata", "support_pins": "/support",
                          "source_sha256": hashlib.sha256(self.raw_source).hexdigest(), "llvm_pins": "/llvm-pins", "llvm_root": "/llvm"}
        fixture = definition_fixtures.DefinitionCoverageTests()
        fixture.setUp()
        self.payloads = dict(RUNTIME) | {probe.versions.LIBRARY: LIBRARY}
        self.tools = copy.deepcopy(TOOLS) | {"/"+probe.versions.LIBRARY: probe._identity(LIBRARY)}
        fixture.built["source"] = probe._identity(self.raw_source)
        fixture.built["tools"] = copy.deepcopy(self.tools)
        # Build-only linker roles must not be confused with the later ordinary
        # compiler runtime subset; each selected runtime role still must match.
        fixture.built["tools"]["/usr/bin/cc"] = probe._identity(b"inert build-only linker")
        self.captured = {"build": fixture.built, "driver": probe._identity(INSTRUMENTED), "runtime": {}}
        for name in probe.capture.production.FIXTURES:
            case = "definition-driver-"+name
            self.captured["runtime"][name] = {"tools": copy.deepcopy(self.tools),
                                               "coverage_profiles": {case: {"raw_profile": stream(OPAQUE)}}}
        self.versioned = {"tools": copy.deepcopy(self.tools), "llvm_inputs": SNAPSHOT.describe()}

    def run_probe(self, failure=None):
        fake = ProcessingDocker(failure)
        with patch.object(probe.builder, "DEFINITION_SOURCE", self.source), patch.object(
            probe.versions, "probe_llvm_versions", return_value=self.versioned
        ), patch.object(probe.capture, "probe_definition_coverage", return_value=self.captured), patch.object(
            probe, "snapshot_llvm_tools", return_value=SNAPSHOT
        ), patch.object(compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(self.payloads), copy.deepcopy(self.tools))), patch.object(
            compiler, "run_trusted_tool", fake
        ):
            result = probe.probe_native_coverage(**self.arguments, docker="/trusted/docker")
        return result, fake

    def test_owned_positive_and_three_specific_refusals_precede_separate_source_export(self):
        result, fake = self.run_probe()
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 5)
        self.assertEqual(len(fake.snapshots), 2)
        merged, exported = fake.snapshots
        for name in probe.capture.production.FIXTURES:
            self.assertEqual(merged["input/profiles/"+name+".profraw"], OPAQUE)
        self.assertEqual(merged["input/profiles/malformed.profraw"], b"\0")
        self.assertNotIn("input/profiles/missing.profraw", merged)
        self.assertNotIn("input/definition-driver.coverage", merged)
        self.assertEqual(exported["input/merged.profdata"], MERGED)
        self.assertEqual(exported["input/definition-driver.coverage"], INSTRUMENTED)
        self.assertEqual(exported["input/definition-driver.rs"], self.raw_source)
        self.assertNotIn("input/profiles/valid.profraw", exported)
        self.assertEqual(result["measurement_status"], "measured-instrumented-source-fixtures")
        self.assertEqual(result["coverage"]["reported_lines_hit"], 6)
        self.assertEqual(result["coverage"]["branch_coverage"], "unmeasured")
        self.assertEqual(result["production_artifact_coverage"], "not-established")
        self.assertEqual(result["eligibility"], "not-evaluated")

    def test_source_and_llvm_admission_refuse_before_any_processing(self):
        self.arguments["source_sha256"] = "b"*64
        with patch.object(probe.versions, "probe_llvm_versions", side_effect=AssertionError("source before tools")), self.assertRaises(probe.NativeCoverageError):
            self.run_probe()
        self.arguments["source_sha256"] = hashlib.sha256(self.raw_source).hexdigest()
        self.source.unlink()
        with self.assertRaises(probe.NativeCoverageError):
            self.run_probe()
        self.source.write_bytes(self.raw_source)
        with patch.object(probe.builder, "DEFINITION_SOURCE", self.source), patch.object(
            probe, "snapshot_llvm_tools", side_effect=probe.LLVMToolsError("fixed")
        ), self.assertRaises(probe.NativeCoverageError):
            probe.probe_native_coverage(**self.arguments)

    def test_every_owned_source_driver_library_catalog_and_runtime_context_must_correspond(self):
        original_capture, original_version = copy.deepcopy(self.captured), copy.deepcopy(self.versioned)
        for mode in ("source", "driver", "library", "catalog", "tools", "runtime", "projection", "profile", "missing"):
            self.captured, self.versioned = copy.deepcopy(original_capture), copy.deepcopy(original_version)
            if mode == "source":
                self.captured["build"]["source"]["sha256"] = "b"*64
            elif mode == "driver":
                self.captured["driver"]["sha256"] = "b"*64
            elif mode == "library":
                self.captured["build"]["tools"]["/"+probe.versions.LIBRARY]["sha256"] = "b"*64
            elif mode == "catalog":
                self.versioned["llvm_inputs"] = {}
            elif mode == "tools":
                self.versioned["tools"] = {}
            elif mode == "runtime":
                self.captured["runtime"]["valid"]["tools"] = {}
            elif mode == "projection":
                self.captured["build"]["cases"][probe.capture.BUILD]["native_projection"]["length"] = 1
            elif mode == "profile":
                self.captured["runtime"]["valid"]["coverage_profiles"]["definition-driver-valid"]["raw_profile"] = stream(b"")
            else:
                del self.captured["runtime"]["valid"]
            with self.subTest(mode=mode), self.assertRaises(probe.NativeCoverageError):
                self.run_probe()

    def test_profile_aggregate_and_stage_reserved_input_collisions_are_bounded(self):
        with patch.object(probe, "MAX_PROFILES", 1), self.assertRaises(probe.NativeCoverageError):
            self.run_probe()
        with self.assertRaises(compiler.CompilerError):
            probe.versions._stage("/trusted", lambda *_: None, SNAPSHOT, inputs={probe.versions.EXECUTABLES["cov"]: b"collision"})
        with self.assertRaises(TypeError):
            probe.probe_native_coverage(**self.arguments, profile_override=OPAQUE)

    def test_commands_profiles_and_refusal_controls_never_accept_unrelated_failures(self):
        for case in compiler.LLVM_PROCESS_RUNS:
            argv = compiler._profile_argv(case)
            self.assertTrue(argv[0].startswith("/opt/coverage/bin/llvm-"))
            self.assertNotIn("RUSTC_BOOTSTRAP", compiler._script(case))
            self.assertIn("LD_LIBRARY_PATH=", compiler._script(case))
            with self.assertRaises(compiler.CompilerError):
                compiler._rustc_argv(case)
            with self.assertRaises(compiler.CompilerError):
                compiler._script(case, capture="definition-coverage")
            if case.startswith("llvm-profile-"):
                for arg in ("merge", "--failure-mode=any", "--sparse", "--num-threads=1"):
                    self.assertIn(arg, argv)
        self.assertEqual(compiler._profile_argv("llvm-profile-mixed")[-4:-2],
                         ("/input/profiles/valid.profraw", "/input/profiles/malformed.profraw"))
        for case in ("llvm-profile-malformed", "llvm-profile-missing", "llvm-profile-mixed"):
            expected = compiler.LLVM_MISSING_REFUSAL if case.endswith("missing") else compiler.LLVM_MALFORMED_REFUSAL
            compiler._case(case, (1, b"", expected, b""))
            for values in ((0, b"", expected, b""), (1, b"", b"unrelated failure", b""),
                           (1, b"unexpected", expected, b""), (1, b"", expected, b"partial output")):
                with self.assertRaises(compiler.CompilerError):
                    compiler._case(case, values)
        for case, valid in (("llvm-profile-merge", (0, b"", b"", MERGED)),
                            ("llvm-coverage-export", (0, SUMMARY, b"", b""))):
            for status, stdout, stderr, artifact in ((139, *valid[1:]), (0, valid[1], b"warning", valid[3]),
                                                     (0, b"", b"", b"")):
                with self.assertRaises(compiler.CompilerError):
                    compiler._case(case, (status, stdout, stderr, artifact))

    def test_transport_control_summary_and_cleanup_failures_cannot_report_measurement(self):
        for failure in ("control", "summary", "run", "framing", "export-status", "remaining", "identity", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.NativeCoverageError):
                self.run_probe(failure)

    def test_each_processing_root_refuses_changed_runtime_context_independently(self):
        original = compiler._compiler_session
        for case in ("llvm-profile-merge", "llvm-coverage-export"):
            def drift(*args, case=case, **kwargs):
                result = original(*args, **kwargs)
                if args[2][0] == case:
                    result["tools"] = {}
                return result
            with self.subTest(case=case), patch.object(compiler, "_compiler_session", side_effect=drift), self.assertRaises(probe.NativeCoverageError):
                self.run_probe()


if __name__ == "__main__":
    unittest.main()
