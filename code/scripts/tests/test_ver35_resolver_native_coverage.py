"""Thirty-two profiles require three exact native handoffs and a joint budget."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_bundled_resolver_coverage as resolver_data
import test_ver35_statement_loader_native_coverage as prior_data
import ver35_resolver_native_coverage as probe
from test_ver35_compiler_probe import frame
from test_ver35_definition_coverage import OPAQUE
from test_ver35_driver_probe import TOOL
from test_ver35_llvm_probe import SNAPSHOT
from test_ver35_statement_coverage import stream
from test_ver35_statement_extra_native_coverage import add_library
from ver35_coverage_frame import CoverageFrame
from ver35_process import ToolResult

compiler = probe.compiler


class ProcessingDocker(prior_data.ProcessingDocker):
    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and argv[argv.index("--name")+1].endswith("-"+probe.MERGE) and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            return ToolResult(0, frame(artifact=prior_data.prior_data.processing_data.MERGED), b"")
        return super().__call__(argv, **kwargs)


class ResolverMeasurementTests(unittest.TestCase):
    def setUp(self):
        self.prior = prior_data.StatementLoaderMeasurementTests()
        self.prior.setUp()
        self.addCleanup(self.prior.doCleanups)
        self.resolver = resolver_data.BundledResolverCoverageTests()
        self.resolver.setUp()
        self.addCleanup(self.resolver.doCleanups)
        self.resolved = self.resolver.capture()[0]
        add_library(self.resolved)
        self.captured, self.loaded = self.prior.captured, self.prior.loaded
        self.arguments, self.tools, self.payloads = self.prior.arguments, self.prior.tools, self.prior.payloads
        self.root = self.prior.fixture.fixture.root
        for name in ("main.rs", "statements.rs", "manifest.json"):
            self.assertEqual((self.resolver.root/name).read_bytes(), (self.root/name).read_bytes())

    def measure(self, failure=None, tools=None):
        fake = ProcessingDocker(failure)
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.base, "snapshot_llvm_tools", return_value=SNAPSHOT) as llvm, patch.object(
            probe.statements, "probe_statement_extra_coverage", return_value=self.captured
        ) as statements, patch.object(probe.loader, "probe_bundled_loader_coverage", return_value=self.loaded) as loader, patch.object(
            probe.resolver, "probe_bundled_resolver_coverage", return_value=self.resolved
        ) as resolver, patch.object(compiler, "run_trusted_tool", fake), patch.object(
            compiler, "_toolchain_bundle", side_effect=tools or (lambda *_a, **_k: (dict(self.payloads), copy.deepcopy(self.tools)))):
            result = probe.probe_resolver_native_coverage(**self.arguments, docker="/trusted/docker")
        return result, fake, llvm, statements, loader, resolver

    def test_four_processing_roots_bind_thirty_two_original_paths_and_identical_source_exports(self):
        result, fake, llvm, *owned = self.measure()
        llvm.assert_called_once_with("/trusted-llvm-pins", artifact_root="/trusted-llvm")
        arguments = {key: value for key, value in self.arguments.items() if key not in ("llvm_pins", "llvm_root")}
        for call in owned:
            call.assert_called_once_with(**arguments, docker="/trusted/docker")
        self.assertEqual(len(fake.snapshots), 4)
        _, merged, summary, detail = fake.snapshots
        expected = tuple("statement-categories-"+name for name in probe.prior.prior.original.production.FIXTURES)
        expected += tuple("statement-extra-"+name for name in probe.statements.extra.FIXTURES)
        expected += tuple("loader-"+name for name in probe.loader.prior.FIXTURES)
        expected += tuple(family+"-"+name for family, fixtures in probe.resolver.production.FIXTURES.items() for name in fixtures)
        self.assertEqual(len(expected), 32)
        self.assertEqual({path for path in merged if path.startswith("input/profiles/")},
                         {"input/profiles/"+name+".profraw" for name in expected} | {"input/profiles/valid.profraw", "input/profiles/malformed.profraw"})
        for name in expected:
            self.assertEqual(merged["input/profiles/"+name+".profraw"], OPAQUE)
        self.assertEqual(merged["input/profiles/valid.profraw"], OPAQUE)
        self.assertEqual(merged["input/profiles/malformed.profraw"], b"\0")
        for staged in (summary, detail):
            self.assertEqual(staged["input/merged.profdata"], prior_data.prior_data.processing_data.MERGED)
            self.assertEqual(staged["input/bundled-definition-driver.coverage"], resolver_data.INSTRUMENTED)
            for name in ("main.rs", "statements.rs", "manifest.json"):
                self.assertEqual(staged["input/producer-src/"+name], (self.root/name).read_bytes())
            self.assertNotIn("input/profiles/valid.profraw", staged)
        self.assertEqual(result["measurement_status"], "measured-instrumented-thirteen-statement-seven-loader-twelve-resolver-fixtures")
        self.assertEqual(result["coverage"]["reported_function_group_line_coverage"]["found"], 3)
        self.assertEqual(result["lines"]["unique_file_lines"]["found"], 2)
        self.assertEqual(result["summary_correspondence"], "exact-normalized-bytes")
        self.assertEqual(result["other_producer_modes"], "not-measured")
        self.assertEqual(result["mapping_completeness"], "not-established")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 8)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_original_source_and_llvm_before_tools_and_public_overrides_remain_closed(self):
        with patch.object(compiler, "_compiler_session", side_effect=AssertionError("before tools")), self.assertRaises(probe.ResolverMeasurementError):
            probe.probe_resolver_native_coverage(**(self.arguments | {"source_bundle_sha256": "invalid"}))
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.base, "snapshot_llvm_tools", side_effect=probe.base.LLVMToolsError("private_marker")), patch.object(
            compiler, "_compiler_session", side_effect=AssertionError("before tools")
        ), self.assertRaises(probe.ResolverMeasurementError) as error:
            probe.probe_resolver_native_coverage(**self.arguments)
        self.assertNotIn("private_marker", str(error.exception))
        for key in ("source_override", "native_override", "profile_override", "report_override", "fixture", "command"):
            with self.assertRaises(TypeError):
                probe.probe_resolver_native_coverage(**self.arguments, **{key: "other"})

    def test_complete_three_owners_then_alias_family_projections_and_build_context_drift_refuse(self):
        saved = copy.deepcopy(self.resolved)
        for mode in ("schema", "source_bundle", "driver", "native_binary_alias", "runtime", "fixtures", "scripts", "family", "projections", "production", "metadata", "support", "tools", "llvm_linker_input", "prod-metadata"):
            self.resolved = copy.deepcopy(saved)
            if mode in ("metadata", "support", "tools", "llvm_linker_input"):
                self.resolved["build"][mode] = {}
            elif mode == "prod-metadata":
                self.resolved["production"]["build"]["metadata"] = {}
            elif mode == "projections":
                self.resolved["production"][mode] = {}
            elif mode == "family":
                self.resolved["runtime"]["module"] = {}
            else:
                self.resolved[mode] = {} if type(self.resolved[mode]) is dict else "other"
            with self.subTest(mode=mode), self.assertRaises(probe.ResolverMeasurementError):
                self.measure()
        self.resolved = saved
        self.loaded["driver"]["sha256"] = "0"*64
        with self.assertRaises(probe.ResolverMeasurementError):
            self.measure()

    def test_independently_valid_divergent_production_or_instrumented_native_cannot_join(self):
        saved = copy.deepcopy(self.resolved)
        with patch.object(probe.sources, "ROOT", self.root):
            source = probe.sources.snapshot_producer_sources(expected_sha256=self.arguments["source_bundle_sha256"])
        for instrumented in (False, True):
            self.resolved = copy.deepcopy(saved)
            build = self.resolved["build"] if instrumented else self.resolved["production"]["build"]
            case = probe.resolver.capture.CASE if instrumented else probe.builder.PRODUCTION
            raw = probe._stream(build["cases"][case]["streams"]["artifact"], compiler.MAX_CAPTURE)+b"inert different native tail"
            build["cases"][case] = compiler._case(case, (0, b"", b"", raw))
            build["driver"] = probe._identity(raw)
            owner = self.resolved if instrumented else self.resolved["production"]
            owner["driver"] = probe._identity(raw)
            if instrumented:
                self.assertEqual(probe.resolver.capture._instrumented(build, source), raw)
            else:
                self.assertEqual(probe.resolver._reference(owner, source), raw)
            with self.subTest(instrumented=instrumented), self.assertRaisesRegex(probe.ResolverMeasurementError, "native or build"):
                probe._profiles(self.captured, self.loaded, self.resolved, source, self.tools)
        self.resolved = saved

    def test_own_profile_frame_hash_case_boolean_status_catalog_and_valid_changed_peer_refuse(self):
        decoded = probe.resolver.uses.uses.decode_use_projection(resolver_data.different_packet(), profile="fixed-fixture")
        probe.resolver.uses._obligations(decoded, "valid")
        saved = copy.deepcopy(self.resolved)
        for mode in ("schema", "mode", "cases", "argv", "profile", "diagnostic", "status", "tools", "peer"):
            self.resolved = copy.deepcopy(saved)
            run, case = self.resolved["runtime"]["use"]["valid"], "use-valid"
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
                raw = resolver_data.different_packet()
                run["cases"][case] = compiler._case(case, (0, b"", b"", raw))
                run["coverage_profiles"][case]["diagnostic"] = CoverageFrame(0, b"", b"", raw, OPAQUE).describe()
            with self.subTest(mode=mode), self.assertRaises(probe.ResolverMeasurementError):
                self.measure()
        self.resolved = saved

    def test_real_thirty_two_profile_joint_boundary_and_one_byte_over_keep_each_frame_valid(self):
        with patch.object(probe.sources, "ROOT", self.root):
            source = probe.sources.snapshot_producer_sources(expected_sha256=self.arguments["source_bundle_sha256"])
        selected = []
        for prefix, owner in (("statement-categories-", self.captured["original"]), ("statement-extra-", self.captured), ("loader-", self.loaded)):
            selected += [(prefix+name, run) for name, run in owner["runtime"].items()]
        selected += [(family+"-"+name, run) for family, runs in self.resolved["runtime"].items() for name, run in runs.items()]
        self.assertEqual(len(selected), 32)

        def profile(case, run, raw):
            row = run["cases"][case]
            values = tuple(probe._stream(row["streams"][key], compiler.MAX_CAPTURE) for key in ("stdout", "stderr", "artifact"))
            run["coverage_profiles"][case] = {"raw_profile": stream(raw), "diagnostic": CoverageFrame(row["returncode"], *values, raw).describe()}

        for index, (case, run) in enumerate(selected):
            size = 512*1024 if index < 3 else 512*1024-28 if index == 3 else 1
            profile(case, run, b"p"*size)
        _, profiles = probe._profiles(self.captured, self.loaded, self.resolved, source, self.tools)
        self.assertEqual((len(profiles), sum(map(len, profiles.values()))), (32, 2*1024*1024))
        case, run = selected[-1]
        profile(case, run, b"pp")
        with self.assertRaisesRegex(probe.ResolverMeasurementError, "aggregate"):
            probe._profiles(self.captured, self.loaded, self.resolved, source, self.tools)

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

            with self.subTest(selected=selected), self.assertRaises(probe.ResolverMeasurementError):
                self.measure(tools=tools)
        for failure in ("control", "summary-drift", "malformed-export", "run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.ResolverMeasurementError):
                self.measure(failure)

    def test_full_thirty_two_path_command_is_ordered_alias_free_and_not_a_capture_role(self):
        paths = tuple("/input/profiles/statement-categories-"+name+".profraw" for name in probe.prior.prior.original.production.FIXTURES)
        paths += tuple("/input/profiles/statement-extra-"+name+".profraw" for name in probe.statements.extra.FIXTURES)
        paths += tuple("/input/profiles/loader-"+name+".profraw" for name in probe.loader.prior.FIXTURES)
        paths += tuple("/input/profiles/"+family+"-"+name+".profraw" for family, fixtures in probe.resolver.production.FIXTURES.items() for name in fixtures)
        self.assertEqual(len(paths), 32)
        self.assertEqual(compiler._profile_argv(probe.MERGE), ("/opt/coverage/bin/llvm-profdata", "merge", "--failure-mode=any", "--sparse", "--num-threads=1", *paths, "-o", "/out/merged.profdata"))
        self.assertNotIn("/input/profiles/valid.profraw", compiler._profile_argv(probe.MERGE))
        for mode in ("definition-coverage", "mir-coverage", "fixture-coverage", "resolver-coverage", "callee-coverage", "statement-coverage", "statement-extra-coverage", "bundled-loader-coverage", "bundled-resolver-coverage"):
            with self.assertRaises(compiler.CompilerError):
                compiler._script(probe.MERGE, capture=mode)
        with self.assertRaises(compiler.CompilerError):
            compiler._rustc_argv(probe.MERGE)
        self.assertNotIn("RUSTC_BOOTSTRAP", compiler._script(probe.MERGE))
        self.assertNotIn("LLVM_PROFILE_FILE", compiler._script(probe.MERGE))


if __name__ == "__main__":
    unittest.main()
