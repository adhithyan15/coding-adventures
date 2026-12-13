"""Opaque loader profiles cannot borrow source roles, packets or read authority."""

from __future__ import annotations

import copy
import json
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_bundled_loader_probe as original
import ver35_bundled_loader_coverage as probe
from test_ver35_compiler_probe import frame
from test_ver35_definition_coverage import INSTRUMENTED, OPAQUE, instrumented_frame
from test_ver35_driver_probe import TOOL
from test_ver35_statement_coverage import stream
from ver35_process import ToolResult

compiler = probe.compiler


class LoaderCoverageDocker(original.LoaderDocker):
    def __init__(self, reference, failure=None):
        super().__init__(failure)
        self.reference = reference

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            name = argv[argv.index("--name")+1].removeprefix(self.name+"-loader-")
            row = self.reference["runtime"][name]["cases"]["loader-"+name]
            values = (row["returncode"], *(probe.capture._stream(row["streams"][key], compiler.MAX_CAPTURE) for key in ("stdout", "stderr", "artifact")))
            if self.failure == "different-peer" and name == "valid":
                packet = json.loads(values[3])
                packet["requests"].append({"index": len(packet["requests"]), "operation": "exists", "target": "other", "result": "absent",
                                           "length": None, "sha256": None})
                values = (*values[:3], original.journals.data.encode(packet))
            raw = b"" if self.failure == "missing-profile" else OPAQUE
            if self.failure == "profile-budget":
                raw = b"x"*(512*1024+1)
            output = frame(*values) if self.failure == "ordinary-frame" else instrumented_frame(values, raw)
            return ToolResult(0, output, b"")
        return super().__call__(argv, **kwargs)


class BundledLoaderCoverageTests(unittest.TestCase):
    def setUp(self):
        self.fixture = original.BundledLoaderTests()
        self.fixture.setUp()
        self.addCleanup(self.fixture.doCleanups)
        self.reference = self.fixture.capture()[0]
        self.arguments, self.root = self.fixture.arguments, self.fixture.root
        self.built = copy.deepcopy(self.reference["build"]) | probe.builder._states(True)
        case = probe.capture.CASE
        self.built.update(cases={case: compiler._case(case, (0, b"", b"", INSTRUMENTED))},
                          invocations={case: list(compiler._profile_argv(case))}, driver=probe._identity(INSTRUMENTED))

    def capture(self, failure=None, tools=None):
        fake = LoaderCoverageDocker(self.reference, failure)
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.production, "probe_bundled_loader", return_value=self.reference) as owned, patch.object(
            probe.builder, "build_bundled_definition_coverage_driver", return_value=self.built
        ) as build, patch.object(compiler, "run_trusted_tool", fake), patch.object(
            compiler, "_toolchain_bundle", side_effect=tools or (lambda *_a, **_k: (dict(original.build_data.RUNTIME), copy.deepcopy(original.build_data.TOOLS)))
        ):
            result = probe.probe_bundled_loader_coverage(**self.arguments, docker="/trusted/docker")
        return result, fake, owned, build

    def test_seven_exact_original_sources_fixed_alias_and_complete_production_packets(self):
        result, fake, owned, build = self.capture()
        owned.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        build.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        self.assertEqual(len(fake.snapshots), 7)
        self.assertEqual(result["driver"], probe._identity(INSTRUMENTED))
        self.assertEqual(result["source_bundle"], self.built["source_bundle"])
        self.assertEqual(result["native_binary_alias"], probe.ALIAS)
        for key in ("profile_format", "measurement_status", "physical_read_observation", "eligibility"):
            self.assertEqual(result[key], {"profile_format": "not-validated", "measurement_status": "not-measured",
                                           "physical_read_observation": "not-established", "eligibility": "not-evaluated"}[key])
        for staged, (name, raw) in zip(fake.snapshots, probe.prior.FIXTURES.items(), strict=True):
            self.assertEqual(staged["input/source-fixture.rs"], raw)
            self.assertEqual(staged["input/source_module.rs"], probe.prior.MODULE)
            self.assertEqual(staged["input/ver35-denied.rs"], probe.prior.DENIED)
            self.assertEqual(staged["opt/rust/bin/ver35-definition-driver"], INSTRUMENTED)
            self.assertNotIn("opt/rust/bin/ver35-bundled-definition-driver", staged)
            run, case = result["runtime"][name], "loader-"+name
            self.assertEqual((run["schema"], run["capture_mode"]), (probe.SCHEMA, probe.MODE))
            for key in ("tools", "cases", "invocations"):
                self.assertEqual(run[key], self.reference["runtime"][name][key])
            self.assertEqual(probe.capture._stream(run["coverage_profiles"][case]["raw_profile"], 512*1024), OPAQUE)
            self.assertNotIn("RUSTC_BOOTSTRAP", result["scripts"][name])
            self.assertIn("LLVM_PROFILE_FILE=/out/native.profraw", result["scripts"][name])
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 7)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])
        for argv, kwargs in fake.calls:
            if argv[2] == "run":
                self.assertEqual(kwargs["max_output"], 2*1024*1024)
                self.assertIn("--read-only", argv)
                self.assertIn("65534:65534", argv)
                self.assertNotIn("--mount", argv)

    def test_source_before_tools_closed_public_api_and_fixed_private_error(self):
        with patch.object(probe.production, "probe_bundled_loader", side_effect=AssertionError("before tools")), self.assertRaises(probe.BundledLoaderCoverageError):
            probe.probe_bundled_loader_coverage(**(self.arguments | {"source_bundle_sha256": "invalid"}))
        for key in ("source_path", "source_override", "native_override", "report_override", "profile", "fixture", "command", "capture"):
            with self.assertRaises(TypeError):
                probe.probe_bundled_loader_coverage(**self.arguments, **{key: "other"})
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.production, "probe_bundled_loader", side_effect=probe.production.BundledLoaderError("private_marker")), self.assertRaises(probe.BundledLoaderCoverageError) as error:
            probe.probe_bundled_loader_coverage(**self.arguments)
        self.assertNotIn("private_marker", str(error.exception))

    def test_complete_production_then_source_native_alias_fixture_journal_and_script_drift(self):
        saved = copy.deepcopy(self.reference)
        for field in ("schema", "source_bundle", "driver", "native_binary_alias", "runtime", "fixtures", "module", "synthetic_denied_file", "scripts", "journals"):
            self.reference = copy.deepcopy(saved)
            self.reference[field] = {} if type(self.reference[field]) is dict else "other"
            with self.subTest(field=field), patch.object(compiler, "_compiler_session", side_effect=AssertionError("before instrumented runtime")), self.assertRaises(probe.BundledLoaderCoverageError):
                self.capture()
        self.reference = saved

    def test_original_recomputed_cases_catalogs_and_intended_journal_witnesses_remain_required(self):
        saved = copy.deepcopy(self.reference)
        for mode in ("case", "argv", "status", "tools", "stable-tools", "build-subset", "budget", "denial"):
            self.reference = copy.deepcopy(saved)
            row = self.reference["runtime"]["valid"]
            if mode in ("case", "argv", "tools"):
                row[{"case": "cases", "argv": "invocations", "tools": "tools"}[mode]] = {}
            elif mode == "status":
                row["cases"]["loader-valid"]["returncode"] = False
            elif mode in ("stable-tools", "build-subset"):
                targets = self.reference["runtime"].values() if mode == "build-subset" else (row,)
                for target in targets:
                    target["tools"][TOOL]["sha256"] = "0"*64
            else:
                name = "budget" if mode == "budget" else "text-denied"
                run, case = self.reference["runtime"][name], "loader-"+name
                values = probe.native._case(run, case)
                packet = json.loads(values[3])
                if mode == "budget":
                    packet["budget_exceeded"] = False
                else:
                    packet["requests"][-1]["operation"] = "binary"
                encoded = original.journals.data.encode(packet)
                retained = {"/input/source-fixture.rs": probe.prior.FIXTURES[name], "/input/source_module.rs": probe.prior.MODULE}
                probe.production.loader.decode_loader_journal(encoded, profile="fixed-fixture", sources=retained)
                run["cases"][case] = compiler._case(case, (*values[:3], encoded))
            with self.subTest(mode=mode), self.assertRaises(probe.BundledLoaderCoverageError):
                self.capture()
        self.reference = saved

    def test_instrumented_source_role_native_elf_and_every_build_context_are_separate(self):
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
            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=AssertionError("before instrumented runtime")), self.assertRaises(probe.BundledLoaderCoverageError):
                self.capture()
        self.built = saved

    def test_runtime_case_profile_diagnostic_hash_boolean_status_and_staged_tool_drift_refuse(self):
        session = compiler._compiler_session
        for mode in ("type", "extra", "schema", "capture_mode", "cases", "invocations", "coverage_profiles", "profile-extra", "profile-type", "diagnostic", "status", "streams", "profile-hash", "empty-profile", "shared-tools", "tools", "no-stage"):
            positive = self.capture()[0]["runtime"]["valid"] if mode == "no-stage" else None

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
                elif mode == "streams":
                    row["streams"]["artifact"]["sha256"] = "0"*64
                elif mode == "profile-hash":
                    value["coverage_profiles"][case]["raw_profile"]["sha256"] = "0"*64
                elif mode == "empty-profile":
                    value["coverage_profiles"][case]["raw_profile"] = stream(b"")
                else:
                    value["tools"][TOOL]["sha256"] = "0"*64
                return value

            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=drift), self.assertRaises(probe.BundledLoaderCoverageError):
                self.capture()
        for failure in ("missing-profile", "ordinary-frame", "profile-budget", "different-peer"):
            with self.subTest(failure=failure), self.assertRaises(probe.BundledLoaderCoverageError):
                self.capture(failure)
        for selected in (1, 2):
            count = 0

            def tools(*_a, selected=selected, **_k):
                nonlocal count
                count += 1
                payloads, identities = dict(original.build_data.RUNTIME), copy.deepcopy(original.build_data.TOOLS)
                if count == selected:
                    payloads["usr/bin/cc"] = b"inert trusted cc"
                    identities["/usr/bin/cc"] = copy.deepcopy(self.built["tools"]["/usr/bin/cc"])
                return payloads, identities

            with self.subTest(selected=selected), self.assertRaises(probe.BundledLoaderCoverageError):
                self.capture(tools=tools)

    def test_new_capture_role_is_closed_and_cleanup_failures_never_make_a_positive(self):
        for case in compiler.PROFILES:
            if case in compiler.LOADER_RUNS - {"loader-installed"}:
                compiler._capture_mode((case,), probe.MODE)
            else:
                with self.subTest(case=case), self.assertRaises(compiler.CompilerError):
                    compiler._capture_mode((case,), probe.MODE)
        for mode in ("standard", "definition-coverage", "mir-coverage", "fixture-coverage", "callee-coverage", "statement-coverage", "statement-extra-coverage"):
            if mode not in ("standard", "callee-coverage"):
                with self.subTest(mode=mode), self.assertRaises(compiler.CompilerError):
                    compiler._capture_mode(("loader-valid",), mode)
        for failure in ("run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.BundledLoaderCoverageError):
                self.capture(failure)


if __name__ == "__main__":
    unittest.main()
