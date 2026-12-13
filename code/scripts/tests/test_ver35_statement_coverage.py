"""Opaque profiles cannot borrow old single-file metrics or peer verdicts."""

from __future__ import annotations

import base64
import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_statement_probe as original
import ver35_statement_coverage as coverage
from test_ver35_definition_coverage import INSTRUMENTED, OPAQUE, instrumented_frame
from test_ver35_driver_probe import TOOL
from ver35_process import ToolResult

compiler = coverage.compiler


def stream(raw):
    return coverage._identity(raw) | {"base64": base64.b64encode(raw).decode("ascii")}


class CoverageDocker(original.StatementDocker):
    def __init__(self, reference, failure=None):
        super().__init__(failure)
        self.reference = reference

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "export-status", "framing"):
            self.calls.append((argv, kwargs))
            name = argv[argv.index("--name")+1].removeprefix(self.name+"-statement-categories-")
            case = "statement-categories-"+name
            row = self.reference["runtime"][name]["cases"][case]
            values = (row["returncode"], *(coverage._stream(row["streams"][key], compiler.MAX_CAPTURE) for key in ("stdout", "stderr", "artifact")))
            profile = b"" if self.failure == "missing-profile" else OPAQUE
            if self.failure == "different-peer":
                raw = original.packet(name)
                raw["bodies"][0]["local_count"] = 3
                values = (0, b"", b"", original.encode(raw))
            if self.failure == "profile-budget":
                profile = b"x"*(512*1024+1)
            output = instrumented_frame(values, profile)
            if self.failure == "ordinary-frame":
                output = original.frame(*values)
            return ToolResult(0, output, b"")
        return super().__call__(argv, **kwargs)


class StatementCoverageTests(unittest.TestCase):
    def setUp(self):
        self.fixture = original.StatementProbeTests()
        self.fixture.setUp()
        self.addCleanup(self.fixture.doCleanups)
        self.reference = self.fixture.run_probe()[0]
        self.root, self.arguments = self.fixture.root, dict(self.fixture.arguments)
        self.built = copy.deepcopy(self.reference["build"]) | coverage.builder._states(True)
        self.built.update(cases={coverage.CASE: compiler._case(coverage.CASE, (0, b"", b"", INSTRUMENTED))},
                          invocations={coverage.CASE: list(compiler._profile_argv(coverage.CASE))}, driver=coverage._identity(INSTRUMENTED))

    def capture(self, failure=None, tools=None):
        fake = CoverageDocker(self.reference, failure)
        with patch.object(coverage.sources, "ROOT", self.root), patch.object(coverage.production, "probe_bundled_statements", return_value=self.reference) as owned, patch.object(
            coverage.builder, "build_bundled_definition_coverage_driver", return_value=self.built
        ) as build, patch.object(compiler, "run_trusted_tool", fake), patch.object(
            compiler, "_toolchain_bundle", side_effect=tools or (lambda *_a, **_k: (dict(original.RUNTIME), copy.deepcopy(original.TOOLS)))
        ):
            result = coverage.probe_statement_coverage(**self.arguments, docker="/trusted/docker")
        return result, fake, owned, build

    def test_ten_finite_peers_stage_original_sources_and_distinct_native_with_opaque_profiles(self):
        result, fake, owned, build = self.capture()
        owned.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        build.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        self.assertEqual(len(fake.snapshots), 10)
        self.assertEqual(result["driver"], coverage._identity(INSTRUMENTED))
        self.assertEqual(result["source_bundle"], self.built["source_bundle"])
        self.assertEqual(result["measurement_status"], "not-measured")
        self.assertEqual(result["profile_format"], "not-validated")
        self.assertEqual(result["production_artifact_coverage"], "not-established")
        self.assertEqual(result["eligibility"], "not-evaluated")
        for staged, (name, raw) in zip(fake.snapshots, coverage.production.FIXTURES.items(), strict=True):
            self.assertEqual(staged["input/mir-fixture.rs"], raw)
            self.assertEqual(staged["opt/rust/bin/ver35-bundled-definition-driver"], INSTRUMENTED)
            run = result["runtime"][name]
            case = "statement-categories-"+name
            self.assertEqual(run["schema"], coverage.SCHEMA)
            self.assertEqual(run["capture_mode"], coverage.MODE)
            for field in ("cases", "tools", "invocations"):
                self.assertEqual(run[field], self.reference["runtime"][name][field])
            self.assertEqual(coverage._stream(run["coverage_profiles"][case]["raw_profile"], 512*1024), OPAQUE)
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 10)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])
        for argv, kwargs in fake.calls:
            if argv[2] == "run":
                self.assertEqual(kwargs["max_output"], 2*1024*1024)
                self.assertIn("--read-only", argv)
                self.assertIn("65534:65534", argv)
                self.assertNotIn("--mount", argv)

    def test_source_admission_before_owned_tools_and_closed_public_api(self):
        with patch.object(coverage.production, "probe_bundled_statements", side_effect=AssertionError("before tools")), self.assertRaises(coverage.StatementCoverageError):
            coverage.probe_statement_coverage(**(self.arguments | {"source_bundle_sha256": "0"*64}))
        for key in ("source_path", "source_override", "native_override", "report_override", "profile", "capture", "command", "fixtures"):
            with self.assertRaises(TypeError):
                coverage.probe_statement_coverage(**self.arguments, **{key: "other"})
        with patch.object(coverage.sources, "ROOT", self.root), patch.object(coverage.production, "probe_bundled_statements", side_effect=coverage.production.StatementProbeError("private_marker")), self.assertRaises(coverage.StatementCoverageError) as error:
            coverage.probe_statement_coverage(**self.arguments)
        self.assertNotIn("private_marker", str(error.exception))

    def test_complete_production_owner_then_wrong_source_case_catalog_script_and_feature_refuse(self):
        saved = copy.deepcopy(self.reference)
        for mode in ("schema", "driver", "source_bundle", "sources", "runtime", "scripts", "feature", "case", "argv", "tools", "subset", "native"):
            self.reference = copy.deepcopy(saved)
            if mode in ("schema", "driver", "source_bundle", "sources", "runtime", "scripts"):
                self.reference[mode] = {} if type(self.reference[mode]) is dict else "other"
            elif mode == "feature":
                self.reference["intrinsic_feature_context"] = "all-contexts"
            elif mode in ("case", "argv", "tools"):
                field = {"case": "cases", "argv": "invocations", "tools": "tools"}[mode]
                self.reference["runtime"]["valid"][field] = {}
            elif mode == "subset":
                for run in self.reference["runtime"].values():
                    run["tools"][TOOL]["sha256"] = "0"*64
            else:
                self.reference["build"]["driver"]["sha256"] = "0"*64
            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=AssertionError("before instrumented runtime")), self.assertRaises(coverage.StatementCoverageError):
                self.capture()
        self.reference = saved
        self.reference["runtime"]["valid"]["tools"]["extra"] = stream(b"different authority")
        with self.assertRaises(coverage.StatementCoverageError):
            self.capture()

    def test_instrumented_role_bytes_and_every_build_context_refuse_drift(self):
        saved = copy.deepcopy(self.built)
        for mode in ("schema", "driver_kind", "instrumentation_request", "source_bundle", "metadata", "support", "tools", "llvm_linker_input", "cases", "invocations", "driver", "status", "stdout", "projection", "stream", "not-elf", "same-native"):
            self.built = copy.deepcopy(saved)
            row = self.built["cases"][coverage.CASE]
            if mode in ("schema", "driver_kind", "instrumentation_request", "source_bundle", "metadata", "support", "tools", "llvm_linker_input", "cases", "invocations", "driver"):
                self.built[mode] = {} if type(self.built[mode]) is dict else "other"
            elif mode == "status":
                row["returncode"] = False
            elif mode == "stdout":
                row["streams"]["stdout"] = stream(b"unexpected")
            elif mode == "projection":
                row["native_projection"]["length"] = 1
            elif mode == "stream":
                row["streams"]["artifact"]["sha256"] = "0"*64
            elif mode == "not-elf":
                row["streams"]["artifact"] = stream(b"not ELF")
            else:
                self.built["cases"][coverage.CASE] = copy.deepcopy(self.reference["build"]["cases"][coverage.builder.PRODUCTION])
                self.built["driver"] = copy.deepcopy(self.reference["driver"])
            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=AssertionError("before instrumented runtime")), self.assertRaises(coverage.StatementCoverageError):
                self.capture()
        self.built = saved

    def test_runtime_packet_profile_diagnostic_status_and_valid_but_different_peer_refuse(self):
        original_session = compiler._compiler_session
        for mode in ("type", "extra", "schema", "capture_mode", "cases", "invocations", "coverage_profiles", "profile-extra", "profile-type", "diagnostic", "status", "streams", "profile-hash", "empty-profile", "shared-tools", "tools"):
            def drift(*args, mode=mode, **kwargs):
                value = original_session(*args, **kwargs)
                case = next(iter(value["cases"]))
                row = value["cases"][case]
                if mode == "type":
                    return None
                if mode == "extra":
                    value["eligibility"] = "invented-pass"
                elif mode in ("schema", "capture_mode", "cases", "invocations", "coverage_profiles", "tools"):
                    value[mode] = {} if type(value[mode]) is dict else "other"
                elif mode == "profile-extra":
                    value["coverage_profiles"][case]["authority"] = "invented"
                elif mode == "profile-type":
                    value["coverage_profiles"][case] = None
                elif mode == "diagnostic":
                    value["coverage_profiles"][case]["diagnostic"]["status"] = 1
                elif mode == "status":
                    row["returncode"] = False
                elif mode == "streams":
                    row["streams"]["artifact"]["sha256"] = "0"*64
                elif mode == "profile-hash":
                    value["coverage_profiles"][case]["raw_profile"]["sha256"] = "0"*64
                elif mode == "empty-profile":
                    value["coverage_profiles"][case]["raw_profile"] = stream(b"")
                else:
                    value["tools"][TOOL]["sha256"] = "0"*64
                return value
            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=drift), self.assertRaises(coverage.StatementCoverageError):
                self.capture()
        for failure in ("missing-profile", "profile-budget", "ordinary-frame", "different-peer", "run", "framing", "export-status", "image-rm-status", "identity", "remaining"):
            with self.subTest(failure=failure), self.assertRaises(coverage.StatementCoverageError):
                self.capture(failure)

    def test_exact_capture_selector_and_command_local_feature_environment(self):
        for case in compiler.PROFILES:
            if case not in compiler.STATEMENT_RUNS:
                with self.assertRaises(compiler.CompilerError):
                    compiler._script(case, capture=coverage.MODE)
                continue
            old, new = compiler._script(case), compiler._script(case, capture=coverage.MODE)
            expected = old.replace("/usr/bin/env ", "/usr/bin/env LLVM_PROFILE_FILE=/out/native.profraw ", 1).replace(
                "ver35-compiler-fixture-v1", "ver35-instrumented-native-frame-v1"
            ) + "[ -s /out/native.profraw ] || exit 125\n/usr/bin/base64 -w 0 /out/native.profraw || exit 125\nprintf '\\n' || exit 125\n"
            self.assertEqual(new, expected)
            self.assertEqual(new.count("LLVM_PROFILE_FILE"), 1)
            self.assertEqual("RUSTC_BOOTSTRAP=1" in new, case == compiler.INTRINSIC_CONTROL)
            self.assertNotIn("export ", new)
            self.assertEqual(compiler._arguments("name", "image", case)[:-1], compiler._arguments("name", "image", case, capture=coverage.MODE)[:-1])
        with patch.object(compiler, "run_trusted_tool", side_effect=AssertionError("before tools")), self.assertRaises(compiler.CompilerError):
            compiler._compiler_session("/unused", lambda *_a: self.fail("before stage"), (compiler.INSTALLED_STATEMENT_CASE,), capture=coverage.MODE)


if __name__ == "__main__":
    unittest.main()
