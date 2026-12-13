"""Opaque callee profiles cannot upgrade error strength or borrow packets."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_bundled_callee_probe as original
import ver35_bundled_callee_coverage as probe
from test_ver35_callee_context_probe import packet
from test_ver35_compiler_probe import frame
from test_ver35_definition_coverage import INSTRUMENTED, OPAQUE, instrumented_frame
from test_ver35_driver_probe import RUNTIME, TOOL, TOOLS
from test_ver35_mir_projection import encode
from test_ver35_statement_coverage import stream
from ver35_process import ToolResult

compiler = probe.compiler


def different_packet():
    value = packet()
    value["callees"]["mir"]["bodies"][0]["blocks"][0]["statement_count"] += 1
    return encode(value)


class CalleeCoverageDocker(original.CalleeDocker):
    def __init__(self, reference, failure=None):
        super().__init__(failure)
        self.reference = reference

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            case = argv[argv.index("--name")+1].removeprefix(self.name+"-")
            row = self.reference["runtime"][case]["cases"][case]
            values = (row["returncode"], *(probe.capture._stream(row["streams"][key], compiler.MAX_CAPTURE) for key in ("stdout", "stderr", "artifact")))
            if self.failure == "different-peer" and case == "callee-context-valid":
                values = (0, b"", b"", different_packet())
            raw = b"" if self.failure == "missing-profile" else OPAQUE
            if self.failure == "profile-budget":
                raw = b"x"*(512*1024+1)
            output = frame(*values) if self.failure == "ordinary-frame" else instrumented_frame(values, raw)
            return ToolResult(0, output, b"")
        return super().__call__(argv, **kwargs)


class BundledCalleeCoverageTests(unittest.TestCase):
    def setUp(self):
        self.fixture = original.BundledCalleeTests()
        self.fixture.setUp()
        self.addCleanup(self.fixture.doCleanups)
        self.reference = self.fixture.capture()[0]
        self.arguments, self.root = self.fixture.arguments, self.fixture.root
        self.built = copy.deepcopy(self.reference["build"]) | probe.builder._states(True)
        case = probe.capture.CASE
        self.built.update(cases={case: compiler._case(case, (0, b"", b"", INSTRUMENTED))},
                          invocations={case: list(compiler._profile_argv(case))}, driver=probe._identity(INSTRUMENTED))

    def capture(self, failure=None, tools=None):
        fake = CalleeCoverageDocker(self.reference, failure)
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.production, "probe_bundled_callees", return_value=self.reference) as owned, patch.object(
            probe.builder, "build_bundled_definition_coverage_driver", return_value=self.built
        ) as build, patch.object(compiler, "run_trusted_tool", fake), patch.object(
            compiler, "_toolchain_bundle", side_effect=tools or (lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS)))):
            result = probe.probe_bundled_callee_coverage(**self.arguments, docker="/trusted/docker")
        return result, fake, owned, build

    def test_eleven_original_maps_native_alias_and_whole_ordinary_packets_stay_exact(self):
        result, fake, owned, build = self.capture()
        for call in (owned, build):
            call.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        self.assertEqual(len(fake.snapshots), 11)
        self.assertEqual(result["driver"], probe._identity(INSTRUMENTED))
        self.assertEqual(result["source_bundle"], self.built["source_bundle"])
        self.assertEqual(result["native_binary_alias"], probe.ALIAS)
        self.assertEqual(result["measurement_status"], "not-measured")
        self.assertEqual(result["profile_format"], "not-validated")
        self.assertEqual(result["production_reference_role"], "typed-mir-valid-production-only")
        self.assertEqual(result["import_policy_scope"], "own-production-four-combined-contexts-only")
        self.assertEqual(result["eligibility"], "not-evaluated")
        for staged, (case, files) in zip(fake.snapshots, ((case, files) for case, files in probe.production._fixtures().items() if case != "typed-mir-valid"), strict=True):
            for path, raw in files.items():
                self.assertEqual(staged[path], raw)
            self.assertEqual(staged["opt/rust/bin/ver35-definition-driver"], INSTRUMENTED)
            self.assertNotIn("opt/rust/bin/ver35-bundled-definition-driver", staged)
            run = result["runtime"][case]
            self.assertEqual((run["schema"], run["capture_mode"]), (probe.SCHEMA, probe.MODE))
            for key in ("tools", "cases", "invocations"):
                self.assertEqual(run[key], self.reference["runtime"][case][key])
            self.assertEqual(probe.capture._stream(run["coverage_profiles"][case]["raw_profile"], 512*1024), OPAQUE)
            self.assertNotIn("RUSTC_BOOTSTRAP", result["scripts"][case])
            self.assertIn("LLVM_PROFILE_FILE=/out/native.profraw", result["scripts"][case])
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 11)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_source_before_tools_closed_api_and_fixed_private_errors(self):
        with patch.object(probe.production, "probe_bundled_callees", side_effect=AssertionError("before tools")), self.assertRaises(probe.BundledCalleeCoverageError):
            probe.probe_bundled_callee_coverage(**(self.arguments | {"source_bundle_sha256": "invalid"}))
        for key in ("source_path", "source_override", "native_override", "report_override", "profile", "fixture", "command", "capture"):
            with self.assertRaises(TypeError):
                probe.probe_bundled_callee_coverage(**self.arguments, **{key: "other"})
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.production, "probe_bundled_callees", side_effect=probe.production.BundledCalleeError("private_marker")), self.assertRaises(probe.BundledCalleeCoverageError) as error:
            probe.probe_bundled_callee_coverage(**self.arguments)
        self.assertNotIn("private_marker", str(error.exception))

    def test_complete_original_owner_then_roles_order_sources_observations_and_error_strength_refuse_drift(self):
        saved = copy.deepcopy(self.reference)
        for mode in ("schema", "source_bundle", "driver", "native_binary_alias", "runtime", "fixtures", "scripts", "observations", "mir_snapshot_relation", "import_policy_scope", "order", "case", "argv", "status", "tools", "stable-tools", "build-subset", "own-predicate"):
            self.reference = copy.deepcopy(saved)
            if mode in ("schema", "source_bundle", "driver", "native_binary_alias", "runtime", "fixtures", "scripts", "observations", "mir_snapshot_relation", "import_policy_scope"):
                self.reference[mode] = {} if type(self.reference[mode]) is dict else "other"
            elif mode == "order":
                self.reference["runtime"] = dict(reversed(tuple(self.reference["runtime"].items())))
            else:
                row = self.reference["runtime"]["callee-context-valid"]
                if mode in ("case", "argv", "tools"):
                    row[{"case": "cases", "argv": "invocations", "tools": "tools"}[mode]] = {}
                elif mode == "status":
                    row["cases"]["callee-context-valid"]["returncode"] = False
                elif mode in ("stable-tools", "build-subset"):
                    targets = self.reference["runtime"].values() if mode == "build-subset" else (row,)
                    for target in targets:
                        target["tools"][TOOL]["sha256"] = "0"*64
                else:
                    raw = original.values("callee-context-valid", "body")[3]
                    probe.production.contexts.context.decode_context(raw)
                    row["cases"]["callee-context-valid"] = compiler._case("callee-context-valid", (0, b"", b"", raw))
            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=AssertionError("before instrumented runtime")), self.assertRaises(probe.BundledCalleeCoverageError):
                self.capture()
        self.reference = saved

    def test_proper_distinct_instrumented_native_and_all_build_context_fields_are_required(self):
        saved = copy.deepcopy(self.built)
        for mode in ("schema", "driver_kind", "instrumentation_request", "source_bundle", "metadata", "support", "tools", "llvm_linker_input", "cases", "invocations", "driver", "status", "stdout", "projection", "stream", "not-elf", "same-native"):
            self.built = copy.deepcopy(saved)
            row = self.built["cases"][probe.capture.CASE]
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
                self.built["cases"][probe.capture.CASE] = copy.deepcopy(self.reference["build"]["cases"][probe.builder.PRODUCTION])
                self.built["driver"] = copy.deepcopy(self.reference["driver"])
            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=AssertionError("before instrumented runtime")), self.assertRaises(probe.BundledCalleeCoverageError):
                self.capture()
        self.built = saved

    def test_frames_profiles_intstatus_catalogs_and_valid_changed_packet_cannot_borrow_production(self):
        decoded = probe.production.contexts.context.decode_context(different_packet())
        probe.production.contexts._premise(decoded)
        probe.production.contexts._intended(decoded, "valid")
        probe.production.contexts.check_core_imports(decoded.extern_projection.canonical)
        session = compiler._compiler_session
        for mode in ("type", "extra", "schema", "capture_mode", "cases", "invocations", "coverage_profiles", "profile-extra", "profile-type", "diagnostic", "status", "stream", "profile-hash", "empty-profile", "shared-tools", "tools", "no-stage"):
            positive = self.capture()[0]["runtime"]["mir-callees-valid"] if mode == "no-stage" else None

            def drift(*args, mode=mode, positive=positive, **kwargs):
                if mode == "no-stage":
                    return copy.deepcopy(positive)
                value = session(*args, **kwargs)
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
                elif mode == "stream":
                    row["streams"]["artifact"]["sha256"] = "0"*64
                elif mode == "profile-hash":
                    value["coverage_profiles"][case]["raw_profile"]["sha256"] = "0"*64
                elif mode == "empty-profile":
                    value["coverage_profiles"][case]["raw_profile"] = stream(b"")
                else:
                    value["tools"][TOOL]["sha256"] = "0"*64
                return value

            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=drift), self.assertRaises(probe.BundledCalleeCoverageError):
                self.capture()
        for failure in ("missing-profile", "ordinary-frame", "profile-budget", "different-peer"):
            with self.subTest(failure=failure), self.assertRaises(probe.BundledCalleeCoverageError):
                self.capture(failure)

    def test_only_eleven_fixed_cases_are_allowed_and_cleanup_failures_do_not_pass(self):
        self.assertEqual(set(probe.production._fixtures()) - {"typed-mir-valid"}, set(compiler.MIR_CALLEE_RUNS | compiler.CALLEE_CONTEXT_RUNS))
        for case in compiler.PROFILES:
            if case in compiler.MIR_CALLEE_RUNS | compiler.CALLEE_CONTEXT_RUNS:
                compiler._capture_mode((case,), probe.MODE)
            else:
                with self.subTest(case=case), self.assertRaises(compiler.CompilerError):
                    compiler._capture_mode((case,), probe.MODE)
        for failure in ("run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.BundledCalleeCoverageError):
                self.capture(failure)


if __name__ == "__main__":
    unittest.main()
