"""Twenty profiles require original native equality and a real joint budget."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_bundled_loader_coverage as loader_data
import test_ver35_statement_extra_native_coverage as prior_data
import ver35_statement_loader_native_coverage as probe
from test_ver35_compiler_probe import frame
from test_ver35_definition_coverage import OPAQUE
from test_ver35_driver_probe import TOOL
from test_ver35_llvm_probe import SNAPSHOT
from test_ver35_statement_coverage import stream
from ver35_coverage_frame import CoverageFrame
from ver35_process import ToolResult

compiler = probe.compiler


class ProcessingDocker(prior_data.ProcessingDocker):
    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and argv[argv.index("--name")+1].endswith("-"+probe.MERGE) and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            return ToolResult(0, frame(artifact=prior_data.processing_data.MERGED), b"")
        return super().__call__(argv, **kwargs)


class StatementLoaderMeasurementTests(unittest.TestCase):
    def setUp(self):
        self.fixture = prior_data.ExtraMeasurementTests()
        self.fixture.setUp()
        self.addCleanup(self.fixture.doCleanups)
        self.loader = loader_data.BundledLoaderCoverageTests()
        self.loader.setUp()
        self.addCleanup(self.loader.doCleanups)
        self.loaded = self.loader.capture()[0]
        prior_data.add_library(self.loaded)
        self.captured = self.fixture.captured
        self.arguments, self.tools, self.payloads = self.fixture.arguments, self.fixture.tools, self.fixture.payloads
        self.assertEqual(self.loader.arguments["source_bundle_sha256"], self.fixture.fixture.arguments["source_bundle_sha256"])
        for name in ("main.rs", "statements.rs", "manifest.json"):
            self.assertEqual((self.loader.root/name).read_bytes(), (self.fixture.fixture.root/name).read_bytes())

    def measure(self, failure=None, tools=None):
        fake = ProcessingDocker(failure)
        with patch.object(probe.sources, "ROOT", self.fixture.fixture.root), patch.object(probe.base, "snapshot_llvm_tools", return_value=SNAPSHOT) as llvm, patch.object(
            probe.statements, "probe_statement_extra_coverage", return_value=self.captured
        ) as statements, patch.object(probe.loader, "probe_bundled_loader_coverage", return_value=self.loaded) as loader, patch.object(
            compiler, "run_trusted_tool", fake
        ), patch.object(compiler, "_toolchain_bundle", side_effect=tools or (lambda *_a, **_k: (dict(self.payloads), copy.deepcopy(self.tools)))):
            result = probe.probe_statement_loader_native_coverage(**self.arguments, docker="/trusted/docker")
        return result, fake, llvm, statements, loader

    def test_four_processing_roots_join_twenty_explicit_original_profiles_and_two_source_exports(self):
        result, fake, llvm, statements, loader = self.measure()
        llvm.assert_called_once_with("/trusted-llvm-pins", artifact_root="/trusted-llvm")
        for owned in (statements, loader):
            owned.assert_called_once_with(**self.fixture.fixture.arguments, docker="/trusted/docker")
        self.assertEqual(len(fake.snapshots), 4)
        _, merged, summary, detail = fake.snapshots
        expected = tuple("statement-categories-"+name for name in probe.prior.original.production.FIXTURES)
        expected += tuple("statement-extra-"+name for name in probe.statements.extra.FIXTURES)
        expected += tuple("loader-"+name for name in probe.loader.prior.FIXTURES)
        self.assertEqual(len(expected), 20)
        self.assertEqual({path for path in merged if path.startswith("input/profiles/")},
                         {"input/profiles/"+name+".profraw" for name in expected} | {"input/profiles/valid.profraw", "input/profiles/malformed.profraw"})
        for name in expected:
            self.assertEqual(merged["input/profiles/"+name+".profraw"], OPAQUE)
        self.assertEqual(merged["input/profiles/valid.profraw"], OPAQUE)
        self.assertEqual(merged["input/profiles/malformed.profraw"], b"\0")
        for staged in (summary, detail):
            self.assertEqual(staged["input/merged.profdata"], prior_data.processing_data.MERGED)
            self.assertEqual(staged["input/bundled-definition-driver.coverage"], loader_data.INSTRUMENTED)
            for name in ("main.rs", "statements.rs", "manifest.json"):
                self.assertEqual(staged["input/producer-src/"+name], (self.fixture.fixture.root/name).read_bytes())
            self.assertNotIn("input/profiles/valid.profraw", staged)
        self.assertEqual(result["measurement_status"], "measured-instrumented-thirteen-statement-seven-loader-fixtures")
        self.assertEqual(result["coverage"]["reported_function_group_line_coverage"]["found"], 3)
        self.assertEqual(result["lines"]["unique_file_lines"]["found"], 2)
        self.assertEqual(result["summary_correspondence"], "exact-normalized-bytes")
        for key in ("mapping_completeness", "physical_read_observation", "effect_closure"):
            self.assertEqual(result[key], "not-established")
        self.assertEqual(result["other_producer_modes"], "not-measured")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 8)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_source_and_llvm_admitted_before_tools_and_public_overrides_remain_closed(self):
        with patch.object(compiler, "_compiler_session", side_effect=AssertionError("before tools")), self.assertRaises(probe.StatementLoaderMeasurementError):
            probe.probe_statement_loader_native_coverage(**(self.arguments | {"source_bundle_sha256": "invalid"}))
        with patch.object(probe.sources, "ROOT", self.fixture.fixture.root), patch.object(probe.base, "snapshot_llvm_tools", side_effect=probe.base.LLVMToolsError("private_marker")), patch.object(
            compiler, "_compiler_session", side_effect=AssertionError("before tools")
        ), self.assertRaises(probe.StatementLoaderMeasurementError) as error:
            probe.probe_statement_loader_native_coverage(**self.arguments)
        self.assertNotIn("private_marker", str(error.exception))
        for key in ("source_override", "native_override", "profile_override", "report_override", "fixture", "command"):
            with self.assertRaises(TypeError):
                probe.probe_statement_loader_native_coverage(**self.arguments, **{key: "other"})

    def test_complete_loader_owner_then_alias_fixture_journal_script_and_build_drift_refuse(self):
        saved = copy.deepcopy(self.loaded)
        for mode in ("schema", "source_bundle", "driver", "native_binary_alias", "runtime", "fixtures", "module", "synthetic_denied_file", "scripts", "journals", "production", "metadata", "support", "tools", "llvm_linker_input", "prod-metadata"):
            self.loaded = copy.deepcopy(saved)
            if mode in ("metadata", "support", "tools", "llvm_linker_input"):
                self.loaded["build"][mode] = {}
            elif mode == "prod-metadata":
                self.loaded["production"]["build"]["metadata"] = {}
            elif mode == "journals":
                self.loaded["production"][mode] = {}
            else:
                self.loaded[mode] = {} if type(self.loaded[mode]) is dict else "other"
            with self.subTest(mode=mode), self.assertRaises(probe.StatementLoaderMeasurementError):
                self.measure()
        self.loaded = saved
        self.captured["extra_production"]["observations"]["scalar"]["import_policy"]["declaration_count"] = 0
        with self.assertRaises(probe.StatementLoaderMeasurementError):
            self.measure()

    def test_different_but_independently_valid_production_or_instrumented_native_cannot_join(self):
        saved = copy.deepcopy(self.loaded)
        for instrumented in (False, True):
            self.loaded = copy.deepcopy(saved)
            build = self.loaded["build"] if instrumented else self.loaded["production"]["build"]
            case = probe.loader.capture.CASE if instrumented else probe.builder.PRODUCTION
            original = probe._stream(build["cases"][case]["streams"]["artifact"], compiler.MAX_CAPTURE)
            raw = original+b"inert different native tail"
            build["cases"][case] = compiler._case(case, (0, b"", b"", raw))
            build["driver"] = probe._identity(raw)
            owner = self.loaded if instrumented else self.loaded["production"]
            owner["driver"] = probe._identity(raw)
            with patch.object(probe.sources, "ROOT", self.fixture.fixture.root):
                source = probe.sources.snapshot_producer_sources(expected_sha256=self.arguments["source_bundle_sha256"])
            if instrumented:
                self.assertEqual(probe.loader.capture._instrumented(build, source), raw)
            else:
                self.assertEqual(probe.loader._reference(owner, source), raw)
            with self.subTest(instrumented=instrumented), self.assertRaisesRegex(probe.StatementLoaderMeasurementError, "native or build"):
                probe._profiles(self.captured, self.loaded, source, self.tools)
        self.loaded = saved

    def test_own_loader_profile_case_hash_diagnostic_status_tools_and_finite_peer_refuse(self):
        saved = copy.deepcopy(self.loaded)
        for mode in ("schema", "mode", "cases", "argv", "profile", "diagnostic", "status", "tools", "peer"):
            self.loaded = copy.deepcopy(saved)
            run, case = self.loaded["runtime"]["valid"], "loader-valid"
            if mode in ("schema", "cases"):
                run[mode] = {} if type(run[mode]) is dict else "other"
            elif mode == "mode":
                run["capture_mode"] = "resolver-coverage"
            elif mode == "argv":
                run["invocations"][case] = ["other"]
            elif mode == "profile":
                run["coverage_profiles"][case]["raw_profile"]["sha256"] = "0"*64
            elif mode == "diagnostic":
                run["coverage_profiles"][case]["diagnostic"]["status"] = 1
            elif mode == "status":
                run["cases"][case]["returncode"] = False
            elif mode == "tools":
                run["tools"][TOOL]["sha256"] = "0"*64
            else:
                value = loader_data.original.journals.journal({"input/source-fixture.rs": probe.loader.prior.FIXTURES["valid"],
                                                              "input/source_module.rs": probe.loader.prior.MODULE}, "valid")
                value["requests"].append({"index": len(value["requests"]), "operation": "exists", "target": "other", "result": "absent",
                                          "length": None, "sha256": None})
                raw = loader_data.original.journals.data.encode(value)
                run["cases"][case] = compiler._case(case, (0, b"", b"", raw))
                run["coverage_profiles"][case]["diagnostic"] = CoverageFrame(0, b"", b"", raw, OPAQUE).describe()
            with self.subTest(mode=mode), self.assertRaises(probe.StatementLoaderMeasurementError):
                self.measure()
        self.loaded = saved

    def test_real_twenty_profile_aggregate_equality_and_one_byte_over_preserve_each_frame(self):
        with patch.object(probe.sources, "ROOT", self.fixture.fixture.root):
            source = probe.sources.snapshot_producer_sources(expected_sha256=self.arguments["source_bundle_sha256"])
        selected = []
        for prefix, owner in (("statement-categories-", self.captured["original"]), ("statement-extra-", self.captured), ("loader-", self.loaded)):
            selected += [(prefix+name, run) for name, run in owner["runtime"].items()]
        self.assertEqual(len(selected), 20)

        def profile(case, run, raw):
            row = run["cases"][case]
            values = tuple(probe._stream(row["streams"][key], compiler.MAX_CAPTURE) for key in ("stdout", "stderr", "artifact"))
            run["coverage_profiles"][case] = {"raw_profile": stream(raw), "diagnostic": CoverageFrame(row["returncode"], *values, raw).describe()}

        for index, (case, run) in enumerate(selected):
            size = 512*1024 if index < 3 else 512*1024-16 if index == 3 else 1
            profile(case, run, b"p"*size)
        _, profiles = probe._profiles(self.captured, self.loaded, source, self.tools)
        self.assertEqual((len(profiles), sum(map(len, profiles.values()))), (20, 2*1024*1024))
        case, run = selected[-1]
        profile(case, run, b"pp")
        with self.assertRaisesRegex(probe.StatementLoaderMeasurementError, "aggregate"):
            probe._profiles(self.captured, self.loaded, source, self.tools)

    def test_each_processing_catalog_normalized_export_and_lifecycle_failure_refuses(self):
        for selected in (2, 3, 4):
            count = 0

            def tools(*_a, selected=selected, **_k):
                nonlocal count
                count += 1
                payloads, identities = dict(self.payloads), copy.deepcopy(self.tools)
                if count == selected:
                    payloads["usr/bin/extra"] = b"inert extra tool"
                    identities["/usr/bin/extra"] = probe._identity(b"inert extra tool")
                return payloads, identities

            with self.subTest(selected=selected), self.assertRaises(probe.StatementLoaderMeasurementError):
                self.measure(tools=tools)
        for failure in ("control", "summary-drift", "malformed-export", "run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.StatementLoaderMeasurementError):
                self.measure(failure)

    def test_full_twenty_path_command_is_ordered_alias_free_and_old_capture_roles_closed(self):
        paths = tuple("/input/profiles/statement-categories-"+name+".profraw" for name in probe.prior.original.production.FIXTURES)
        paths += tuple("/input/profiles/statement-extra-"+name+".profraw" for name in probe.statements.extra.FIXTURES)
        paths += tuple("/input/profiles/loader-"+name+".profraw" for name in probe.loader.prior.FIXTURES)
        self.assertEqual(compiler._profile_argv(probe.MERGE), ("/opt/coverage/bin/llvm-profdata", "merge", "--failure-mode=any", "--sparse", "--num-threads=1", *paths, "-o", "/out/merged.profdata"))
        self.assertNotIn("/input/profiles/valid.profraw", compiler._profile_argv(probe.MERGE))
        for mode in ("definition-coverage", "mir-coverage", "fixture-coverage", "resolver-coverage", "callee-coverage", "statement-coverage", "statement-extra-coverage", "bundled-loader-coverage"):
            with self.assertRaises(compiler.CompilerError):
                compiler._script(probe.MERGE, capture=mode)
        with self.assertRaises(compiler.CompilerError):
            compiler._rustc_argv(probe.MERGE)
        self.assertNotIn("RUSTC_BOOTSTRAP", compiler._script(probe.MERGE))
        self.assertNotIn("LLVM_PROFILE_FILE", compiler._script(probe.MERGE))


if __name__ == "__main__":
    unittest.main()
