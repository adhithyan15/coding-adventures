"""Fifty-one profiles require four original native handoffs and one budget."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_bundled_extractor_coverage as extractor_data
import test_ver35_resolver_native_coverage as prior_data
import ver35_extractor_native_coverage as probe
from test_ver35_compiler_probe import frame
from test_ver35_definition_coverage import OPAQUE
from test_ver35_driver_probe import TOOL
from test_ver35_llvm_probe import SNAPSHOT
from test_ver35_native_coverage_probe import MERGED
from test_ver35_statement_coverage import stream
from test_ver35_statement_extra_native_coverage import add_library
from ver35_coverage_frame import CoverageFrame
from ver35_process import ToolResult

compiler = probe.compiler


class ProcessingDocker(prior_data.ProcessingDocker):
    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and argv[argv.index("--name")+1].endswith("-"+probe.MERGE) and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            return ToolResult(0, frame(artifact=MERGED), b"")
        return super().__call__(argv, **kwargs)


class ExtractorMeasurementTests(unittest.TestCase):
    def setUp(self):
        self.prior = prior_data.ResolverMeasurementTests()
        self.prior.setUp()
        self.addCleanup(self.prior.doCleanups)
        self.extractor = extractor_data.BundledExtractorCoverageTests()
        self.extractor.setUp()
        self.addCleanup(self.extractor.doCleanups)
        self.extracted = self.extractor.capture()[0]
        add_library(self.extracted)
        self.captured, self.loaded, self.resolved = self.prior.captured, self.prior.loaded, self.prior.resolved
        self.arguments, self.tools, self.payloads, self.root = self.prior.arguments, self.prior.tools, self.prior.payloads, self.prior.root
        for name in ("main.rs", "statements.rs", "manifest.json"):
            self.assertEqual((self.extractor.root/name).read_bytes(), (self.root/name).read_bytes())

    def measure(self, failure=None, tools=None):
        fake = ProcessingDocker(failure)
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.base, "snapshot_llvm_tools", return_value=SNAPSHOT) as llvm, patch.object(
            probe.statements, "probe_statement_extra_coverage", return_value=self.captured
        ) as statements, patch.object(probe.loader, "probe_bundled_loader_coverage", return_value=self.loaded) as loader, patch.object(
            probe.resolver, "probe_bundled_resolver_coverage", return_value=self.resolved
        ) as resolver, patch.object(probe.extractor, "probe_bundled_extractor_coverage", return_value=self.extracted) as extractor, patch.object(
            compiler, "run_trusted_tool", fake
        ), patch.object(compiler, "_toolchain_bundle", side_effect=tools or (lambda *_a, **_k: (dict(self.payloads), copy.deepcopy(self.tools)))):
            result = probe.probe_extractor_native_coverage(**self.arguments, docker="/trusted/docker")
        return result, fake, llvm, statements, loader, resolver, extractor

    def names(self):
        names = tuple("statement-categories-"+name for name in probe.prior.prior.prior.original.production.FIXTURES)
        names += tuple("statement-extra-"+name for name in probe.statements.extra.FIXTURES)
        names += tuple("loader-"+name for name in probe.loader.prior.FIXTURES)
        names += tuple(family+"-"+name for family, fixtures in probe.resolver.production.FIXTURES.items() for name in fixtures)
        return names+tuple(probe.extractor.production._fixtures())

    def test_four_processing_roots_bind_fifty_one_original_paths_and_two_source_exports(self):
        result, fake, llvm, *owned = self.measure()
        llvm.assert_called_once_with("/trusted-llvm-pins", artifact_root="/trusted-llvm")
        arguments = {key: value for key, value in self.arguments.items() if key not in ("llvm_pins", "llvm_root")}
        for call in owned:
            call.assert_called_once_with(**arguments, docker="/trusted/docker")
        self.assertEqual(len(fake.snapshots), 4)
        _, merged, summary, detail = fake.snapshots
        names = self.names()
        self.assertEqual(len(names), 51)
        self.assertEqual({path for path in merged if path.startswith("input/profiles/")},
                         {"input/profiles/"+name+".profraw" for name in names} | {"input/profiles/valid.profraw", "input/profiles/malformed.profraw"})
        for name in names:
            self.assertEqual(merged["input/profiles/"+name+".profraw"], OPAQUE)
        self.assertEqual(merged["input/profiles/valid.profraw"], OPAQUE)
        self.assertEqual(merged["input/profiles/malformed.profraw"], b"\0")
        for staged in (summary, detail):
            self.assertEqual(staged["input/merged.profdata"], MERGED)
            self.assertEqual(staged["input/bundled-definition-driver.coverage"], extractor_data.INSTRUMENTED)
            for name in ("main.rs", "statements.rs", "manifest.json"):
                self.assertEqual(staged["input/producer-src/"+name], (self.root/name).read_bytes())
            self.assertNotIn("input/profiles/valid.profraw", staged)
        self.assertEqual(result["measurement_status"], "measured-instrumented-thirteen-statement-seven-loader-twelve-resolver-nineteen-extractor-fixtures")
        self.assertEqual(result["coverage"]["reported_function_group_line_coverage"]["found"], 3)
        self.assertEqual(result["lines"]["unique_file_lines"]["found"], 2)
        self.assertEqual(result["summary_correspondence"], "exact-normalized-bytes")
        self.assertEqual(result["other_producer_modes"], "not-measured")
        self.assertEqual(result["mapping_completeness"], "not-established")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 8)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_original_source_and_llvm_before_tools_and_public_overrides_remain_closed(self):
        with patch.object(compiler, "_compiler_session", side_effect=AssertionError("before tools")), self.assertRaises(probe.ExtractorMeasurementError):
            probe.probe_extractor_native_coverage(**(self.arguments | {"source_bundle_sha256": "invalid"}))
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.base, "snapshot_llvm_tools", side_effect=probe.base.LLVMToolsError("private_marker")), patch.object(
            compiler, "_compiler_session", side_effect=AssertionError("before tools")
        ), self.assertRaises(probe.ExtractorMeasurementError) as error:
            probe.probe_extractor_native_coverage(**self.arguments)
        self.assertNotIn("private_marker", str(error.exception))
        for key in ("source_override", "native_override", "profile_override", "report_override", "fixture", "command"):
            with self.assertRaises(TypeError):
                probe.probe_extractor_native_coverage(**self.arguments, **{key: "other"})

    def test_complete_four_owners_then_alias_order_maps_observations_error_strength_and_context_refuse(self):
        saved = copy.deepcopy(self.extracted)
        for mode in ("schema", "source_bundle", "driver", "native_binary_alias", "runtime", "fixtures", "scripts", "order", "observations", "production", "legacy_error_premise", "structured_error_premise", "metadata", "support", "tools", "llvm_linker_input", "prod-metadata"):
            self.extracted = copy.deepcopy(saved)
            if mode in ("metadata", "support", "tools", "llvm_linker_input"):
                self.extracted["build"][mode] = {}
            elif mode == "prod-metadata":
                self.extracted["production"]["build"]["metadata"] = {}
            elif mode == "observations":
                self.extracted["production"][mode] = {}
            elif mode == "order":
                self.extracted["runtime"] = dict(reversed(tuple(self.extracted["runtime"].items())))
            else:
                self.extracted[mode] = {} if type(self.extracted[mode]) is dict else "other"
            with self.subTest(mode=mode), self.assertRaises(probe.ExtractorMeasurementError):
                self.measure()
        self.extracted = saved
        self.loaded["driver"]["sha256"] = "0"*64
        with self.assertRaises(probe.ExtractorMeasurementError):
            self.measure()

    def test_independently_valid_divergent_production_or_instrumented_native_cannot_join(self):
        saved = copy.deepcopy(self.extracted)
        with patch.object(probe.sources, "ROOT", self.root):
            source = probe.sources.snapshot_producer_sources(expected_sha256=self.arguments["source_bundle_sha256"])
        for instrumented in (False, True):
            self.extracted = copy.deepcopy(saved)
            build = self.extracted["build"] if instrumented else self.extracted["production"]["build"]
            case = probe.extractor.capture.CASE if instrumented else probe.builder.PRODUCTION
            raw = probe._stream(build["cases"][case]["streams"]["artifact"], compiler.MAX_CAPTURE)+b"inert different native tail"
            build["cases"][case] = compiler._case(case, (0, b"", b"", raw))
            build["driver"] = probe._identity(raw)
            owner = self.extracted if instrumented else self.extracted["production"]
            owner["driver"] = probe._identity(raw)
            if instrumented:
                self.assertEqual(probe.extractor.capture._instrumented(build, source), raw)
            else:
                self.assertEqual(probe.extractor._reference(owner, source), raw)
            with self.subTest(instrumented=instrumented), self.assertRaisesRegex(probe.ExtractorMeasurementError, "native or build"):
                probe._profiles(self.captured, self.loaded, self.resolved, self.extracted, source, self.tools)
        self.extracted = saved

    def test_own_profile_frame_hash_case_boolean_status_catalog_and_valid_changed_peer_refuse(self):
        raw = extractor_data.different_packet()
        value = probe.extractor.production.definitions.decode_inventory(raw, profile="fixed-fixture")
        probe.extractor.production.definitions._premise(value)
        saved = copy.deepcopy(self.extracted)
        for mode in ("schema", "mode", "cases", "argv", "profile", "diagnostic", "status", "tools", "peer"):
            self.extracted = copy.deepcopy(saved)
            run, case = self.extracted["runtime"]["definition-driver-valid"], "definition-driver-valid"
            if mode in ("schema", "cases"):
                run[mode] = {} if type(run[mode]) is dict else "other"
            elif mode == "mode":
                run["capture_mode"] = "fixture-coverage"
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
                run["cases"][case] = compiler._case(case, (0, b"", b"", raw))
                run["coverage_profiles"][case]["diagnostic"] = CoverageFrame(0, b"", b"", raw, OPAQUE).describe()
            with self.subTest(mode=mode), self.assertRaises(probe.ExtractorMeasurementError):
                self.measure()
        self.extracted = saved

    def test_real_fifty_one_profile_joint_boundary_and_one_byte_over_keep_every_frame_valid(self):
        with patch.object(probe.sources, "ROOT", self.root):
            source = probe.sources.snapshot_producer_sources(expected_sha256=self.arguments["source_bundle_sha256"])
        selected = []
        for prefix, owner in (("statement-categories-", self.captured["original"]), ("statement-extra-", self.captured), ("loader-", self.loaded)):
            selected += [(prefix+name, run) for name, run in owner["runtime"].items()]
        selected += [(family+"-"+name, run) for family, runs in self.resolved["runtime"].items() for name, run in runs.items()]
        selected += list(self.extracted["runtime"].items())
        self.assertEqual(len(selected), 51)

        def profile(case, run, raw):
            row = run["cases"][case]
            values = tuple(probe._stream(row["streams"][key], compiler.MAX_CAPTURE) for key in ("stdout", "stderr", "artifact"))
            run["coverage_profiles"][case] = {"raw_profile": stream(raw), "diagnostic": CoverageFrame(row["returncode"], *values, raw).describe()}

        for index, (case, run) in enumerate(selected):
            size = 512*1024 if index < 3 else 512*1024-47 if index == 3 else 1
            profile(case, run, b"p"*size)
        _, profiles = probe._profiles(self.captured, self.loaded, self.resolved, self.extracted, source, self.tools)
        self.assertEqual((len(profiles), sum(map(len, profiles.values()))), (51, 2*1024*1024))
        case, run = selected[-1]
        profile(case, run, b"pp")
        with self.assertRaisesRegex(probe.ExtractorMeasurementError, "aggregate"):
            probe._profiles(self.captured, self.loaded, self.resolved, self.extracted, source, self.tools)

    def test_processing_catalog_export_normalization_and_lifecycle_failures_refuse(self):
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

            with self.subTest(selected=selected), self.assertRaises(probe.ExtractorMeasurementError):
                self.measure(tools=tools)
        for failure in ("control", "summary-drift", "malformed-export", "run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.ExtractorMeasurementError):
                self.measure(failure)

    def test_fifty_one_path_order_alias_exclusion_and_closed_standard_only_role(self):
        paths = tuple("/input/profiles/"+name+".profraw" for name in self.names())
        self.assertEqual(len(paths), 51)
        self.assertEqual(compiler._profile_argv(probe.MERGE), ("/opt/coverage/bin/llvm-profdata", "merge", "--failure-mode=any", "--sparse", "--num-threads=1", *paths, "-o", "/out/merged.profdata"))
        self.assertNotIn("/input/profiles/valid.profraw", compiler._profile_argv(probe.MERGE))
        for mode in ("definition-coverage", "mir-coverage", "fixture-coverage", "resolver-coverage", "callee-coverage", "statement-coverage", "statement-extra-coverage", "bundled-loader-coverage", "bundled-resolver-coverage", "bundled-extractor-coverage"):
            with self.assertRaises(compiler.CompilerError):
                compiler._script(probe.MERGE, capture=mode)
        with self.assertRaises(compiler.CompilerError):
            compiler._rustc_argv(probe.MERGE)
        self.assertNotIn("RUSTC_BOOTSTRAP", compiler._script(probe.MERGE))
        self.assertNotIn("LLVM_PROFILE_FILE", compiler._script(probe.MERGE))


if __name__ == "__main__":
    unittest.main()
