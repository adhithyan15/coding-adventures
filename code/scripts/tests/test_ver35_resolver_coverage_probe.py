"""Closed thirty-eight-profile processing retains unresolved mapping and effects."""

from __future__ import annotations

import copy
import hashlib
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_resolver_coverage as capture_fixtures
import ver35_resolver_coverage_probe as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_llvm_probe import LIBRARY, SNAPSHOT
from test_ver35_native_coverage_probe import MERGED, SUMMARY, stream
from test_ver35_native_line_probe import detail
from ver35_process import ToolResult

compiler = probe.compiler


class ResolverProcessingDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            case = argv[argv.index("--name")+1].removeprefix(self.name+"-")
            if case == probe.MERGE:
                output = frame(artifact=MERGED)
            elif case == "llvm-coverage-export":
                output = frame(stdout=b"bad summary" if self.failure == "summary" else SUMMARY, artifact=b"")
            elif case == "llvm-coverage-lines":
                output = frame(stdout=detail(hits=5 if self.failure == "detail-drift" else 6), artifact=b"")
            else:
                expected = compiler.LLVM_MISSING_REFUSAL if case.endswith("missing") else compiler.LLVM_MALFORMED_REFUSAL
                output = frame(1, stderr=b"unrelated failure" if self.failure == "control" else expected, artifact=b"")
            return ToolResult(0, output, b"")
        result = super().__call__(argv, **kwargs)
        if argv[2] == "import":
            self.snapshots.append(dict(self.staged))
        return result


class ResolverCoverageProbeTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.source = Path(self.temp.name)/"producer.rs"
        self.raw_source = b"// retained producer\n"*16
        self.source.write_bytes(self.raw_source)
        fixture = capture_fixtures.ResolverCoverageTests()
        fixture.setUp()
        self.payloads = dict(RUNTIME) | {probe.versions.LIBRARY: LIBRARY}
        self.tools = copy.deepcopy(TOOLS) | {"/"+probe.versions.LIBRARY: probe._identity(LIBRARY)}
        fixture.built["source"] = probe._identity(self.raw_source)
        fixture.built["tools"] = copy.deepcopy(self.tools) | {"/usr/bin/cc": probe._identity(b"inert build-only linker")}
        self.captured = {"schema": "ver35-resolver-coverage-probe-v1", "build": fixture.built,
                         "driver": probe._identity(capture_fixtures.INSTRUMENTED), "runtime": {}}
        for case in probe.CASES:
            runtime = fixture.session(case)
            runtime.update(tools=copy.deepcopy(self.tools), schema="ver35-instrumented-resolver-session-v1", capture_mode="resolver-coverage",
                           coverage_profiles={case: {"raw_profile": stream(capture_fixtures.OPAQUE)}})
            self.captured["runtime"][case] = runtime
        self.versioned = {"tools": copy.deepcopy(self.tools), "llvm_inputs": SNAPSHOT.describe()}
        self.arguments = {"toolchain": "/trusted", "metadata_pins": "/metadata", "support_pins": "/support",
                          "source_sha256": hashlib.sha256(self.raw_source).hexdigest(), "llvm_pins": "/llvm-pins", "llvm_root": "/llvm"}

    def run_probe(self, failure=None):
        fake = ResolverProcessingDocker(failure)
        with patch.object(probe.builder, "DEFINITION_SOURCE", self.source), patch.object(probe, "snapshot_llvm_tools", return_value=SNAPSHOT), patch.object(
            probe.versions, "probe_llvm_versions", return_value=self.versioned
        ), patch.object(probe.capture, "probe_resolver_coverage", return_value=self.captured), patch.object(
            compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(self.payloads), copy.deepcopy(self.tools))
        ), patch.object(compiler, "run_trusted_tool", fake):
            result = probe.probe_resolver_native_coverage(**self.arguments, docker="/trusted/docker")
        return result, fake

    def test_thirty_eight_named_profiles_alias_only_negative_and_two_separate_owned_exports(self):
        result, fake = self.run_probe()
        self.assertEqual(len(fake.snapshots), 3)
        merge, summary, lines = fake.snapshots
        for case in probe.CASES:
            self.assertEqual(merge["input/profiles/"+case+".profraw"], capture_fixtures.OPAQUE)
        self.assertEqual(merge["input/profiles/valid.profraw"], capture_fixtures.OPAQUE)
        self.assertEqual(merge["input/profiles/malformed.profraw"], b"\0")
        self.assertNotIn("input/profiles/missing.profraw", merge)
        for snapshot in (summary, lines):
            self.assertEqual(snapshot["input/merged.profdata"], MERGED)
            self.assertEqual(snapshot["input/definition-driver.coverage"], capture_fixtures.INSTRUMENTED)
            self.assertEqual(snapshot["input/definition-driver.rs"], self.raw_source)
            self.assertNotIn("input/profiles/valid.profraw", snapshot)
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 6)
        self.assertEqual(result["measurement_status"], "measured-instrumented-fixed-resolver-fixtures")
        self.assertEqual(result["summary_correspondence"], "exact-normalized-bytes")
        self.assertEqual(result["mapping_completeness"], "not-established")
        self.assertEqual(result["summary_reconciliation"], "not-established")
        self.assertEqual(result["production_artifact_coverage"], "not-established")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_new_positive_merger_is_closed_thirty_eight_paths_and_old_four_path_command_unchanged(self):
        self.assertEqual(len(probe.CASES), 38)
        self.assertEqual(set(probe.CASES), compiler.RESOLVER_COVERAGE_RUNS)
        argv = compiler._profile_argv(probe.MERGE)
        for argument in ("merge", "--failure-mode=any", "--sparse", "--num-threads=1"):
            self.assertIn(argument, argv)
        self.assertEqual(argv[5:-2], tuple("/input/profiles/"+case+".profraw" for case in probe.CASES))
        self.assertNotIn("/input/profiles/valid.profraw", argv)
        self.assertEqual(compiler._profile_argv("llvm-profile-merge")[5:-2],
                         tuple("/input/profiles/"+name+".profraw" for name in ("valid", "unsupported", "type-error", "argument-error")))
        with self.assertRaises(compiler.CompilerError):
            compiler._rustc_argv(probe.MERGE)
        for mode in ("definition-coverage", "mir-coverage", "fixture-coverage", "resolver-coverage"):
            with self.assertRaises(compiler.CompilerError):
                compiler._script(probe.MERGE, capture=mode)
        for values in ((1, b"", b"", MERGED), (0, b"unexpected", b"", MERGED), (0, b"", b"warning", MERGED), (0, b"", b"", b"")):
            with self.assertRaises(compiler.CompilerError):
                compiler._case(probe.MERGE, values)
        with self.assertRaises(TypeError):
            probe.probe_resolver_native_coverage(**self.arguments, profiles_override={})

    def test_source_and_role_admission_precede_any_tool(self):
        self.arguments["source_sha256"] = "b"*64
        with self.assertRaises(probe.ResolverMeasurementError):
            self.run_probe()
        self.arguments["source_sha256"] = hashlib.sha256(self.raw_source).hexdigest()
        self.source.unlink()
        with self.assertRaises(probe.ResolverMeasurementError):
            self.run_probe()
        self.source.write_bytes(self.raw_source)
        with patch.object(probe.builder, "DEFINITION_SOURCE", self.source), patch.object(
            probe, "snapshot_llvm_tools", side_effect=probe.LLVMToolsError("fixed")
        ), patch.object(probe.versions, "probe_llvm_versions", side_effect=AssertionError("admission before tools")), self.assertRaises(probe.ResolverMeasurementError):
            probe.probe_resolver_native_coverage(**self.arguments)

    def test_source_elf_catalog_library_and_selected_build_runtime_roles_must_match(self):
        original, versioned = copy.deepcopy(self.captured), copy.deepcopy(self.versioned)
        for mode in ("schema", "source", "driver", "projection", "library", "catalog", "tools", "build-tools"):
            self.captured, self.versioned = copy.deepcopy(original), copy.deepcopy(versioned)
            if mode == "schema":
                self.captured["schema"] = "other"
            elif mode == "source":
                self.captured["build"]["source"]["sha256"] = "b"*64
            elif mode == "driver":
                self.captured["driver"]["sha256"] = "b"*64
            elif mode == "projection":
                self.captured["build"]["cases"][probe.capture.builder._profile("definitions-coverage")[2]]["native_projection"]["length"] = 1
            elif mode == "library":
                self.captured["build"]["tools"]["/"+probe.versions.LIBRARY]["sha256"] = "b"*64
            elif mode == "catalog":
                self.versioned["llvm_inputs"] = {}
            elif mode == "tools":
                self.versioned["tools"] = {}
            else:
                del self.captured["build"]["tools"][next(iter(TOOLS))]
            with self.subTest(mode=mode), self.assertRaises(probe.ResolverMeasurementError):
                self.run_probe()

    def test_exact_profile_cardinality_schema_identity_and_aggregate_limits(self):
        original = copy.deepcopy(self.captured)
        for mode in ("missing", "extra", "mode", "schema", "profile-keys", "cases", "invocations", "argv", "oversize", "empty", "identity", "runtime"):
            self.captured = copy.deepcopy(original)
            case = probe.CASES[0]
            run = self.captured["runtime"][case]
            if mode == "missing":
                del self.captured["runtime"][case]
            elif mode == "extra":
                self.captured["runtime"]["other"] = copy.deepcopy(run)
            elif mode == "mode":
                run["capture_mode"] = "definition-coverage"
            elif mode == "schema":
                run["schema"] = "other"
            elif mode == "profile-keys":
                run["coverage_profiles"]["other"] = run["coverage_profiles"][case]
            elif mode == "cases":
                run["cases"] = {}
            elif mode == "invocations":
                run["invocations"] = {}
            elif mode == "argv":
                run["invocations"][case] = ["/opt/rust/bin/ver35-definition-driver", "unreviewed-mode"]
            elif mode == "oversize":
                run["coverage_profiles"][case]["raw_profile"] = stream(b"x"*(512*1024+1))
            elif mode == "empty":
                run["coverage_profiles"][case]["raw_profile"] = stream(b"")
            elif mode == "identity":
                run["coverage_profiles"][case]["raw_profile"]["sha256"] = "b"*64
            else:
                run["tools"] = {}
            with self.subTest(mode=mode), self.assertRaises(probe.ResolverMeasurementError):
                self.run_probe()
        self.captured = original
        with patch.object(probe, "MAX_PROFILES", 1), self.assertRaises(probe.ResolverMeasurementError):
            self.run_probe()

    def test_all_processing_roots_independently_refuse_tool_context_drift(self):
        original = compiler._compiler_session
        for case in (probe.MERGE, "llvm-coverage-export", "llvm-coverage-lines"):
            def drift(*args, case=case, **kwargs):
                result = original(*args, **kwargs)
                if args[2][0] == case:
                    result["tools"] = {}
                return result
            with self.subTest(case=case), patch.object(compiler, "_compiler_session", side_effect=drift), self.assertRaises(probe.ResolverMeasurementError):
                self.run_probe()

    def test_control_summary_detail_transport_and_teardown_failures_do_not_measure(self):
        for failure in ("control", "summary", "detail-drift", "run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.ResolverMeasurementError):
                self.run_probe(failure)


if __name__ == "__main__":
    unittest.main()
