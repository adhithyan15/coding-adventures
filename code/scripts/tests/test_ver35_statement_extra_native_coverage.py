"""Independent extra-policy and export admission retain every measurement gap."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_bundled_native_coverage as processing_data
import test_ver35_statement_extra_coverage as capture_data
import test_ver35_statement_extra_probe as extra_data
import ver35_statement_extra_native_coverage as probe
from test_ver35_compiler_probe import frame
from test_ver35_definition_coverage import OPAQUE
from test_ver35_driver_probe import TOOL
from test_ver35_llvm_probe import LIBRARY, SNAPSHOT
from ver35_coverage_frame import CoverageFrame
from ver35_process import ToolResult

compiler = probe.compiler


class ProcessingDocker(processing_data.ProcessingDocker):
    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and argv[argv.index("--name")+1].endswith("-"+probe.MERGE) and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            return ToolResult(0, frame(artifact=processing_data.MERGED), b"")
        return super().__call__(argv, **kwargs)


def add_library(value, seen=None):
    seen = set() if seen is None else seen
    if type(value) is dict:
        if id(value) in seen:
            return
        seen.add(id(value))
        if "tools" in value:
            value["tools"]["/"+probe.base.llvm.LIBRARY] = probe._identity(LIBRARY)
        for child in value.values():
            add_library(child, seen)
    elif type(value) is list:
        for child in value:
            add_library(child, seen)


class ExtraMeasurementTests(unittest.TestCase):
    def setUp(self):
        self.fixture = capture_data.ExtraCoverageTests()
        self.fixture.setUp()
        self.addCleanup(self.fixture.doCleanups)
        self.captured = self.fixture.capture()[0]
        add_library(self.captured)
        self.tools = copy.deepcopy(extra_data.original.TOOLS) | {"/"+probe.base.llvm.LIBRARY: probe._identity(LIBRARY)}
        self.payloads = dict(extra_data.original.RUNTIME) | {probe.base.llvm.LIBRARY: LIBRARY}
        self.arguments = self.fixture.arguments | {"llvm_pins": "/trusted-llvm-pins", "llvm_root": "/trusted-llvm"}

    def measure(self, failure=None, tools=None, captured=None):
        fake = ProcessingDocker(failure)
        with patch.object(probe.sources, "ROOT", self.fixture.root), patch.object(probe.base, "snapshot_llvm_tools", return_value=SNAPSHOT) as llvm, patch.object(
            probe.capture, "probe_statement_extra_coverage", return_value=self.captured if captured is None else captured
        ) as owned, patch.object(compiler, "run_trusted_tool", fake), patch.object(
            compiler, "_toolchain_bundle", side_effect=tools or (lambda *_a, **_k: (dict(self.payloads), copy.deepcopy(self.tools)))
        ):
            result = probe.probe_statement_extra_native_coverage(**self.arguments, docker="/trusted/docker")
        return result, fake, llvm, owned

    def test_four_owned_processing_roots_bind_thirteen_paths_and_two_original_exports(self):
        result, fake, llvm, owned = self.measure()
        llvm.assert_called_once_with("/trusted-llvm-pins", artifact_root="/trusted-llvm")
        owned.assert_called_once_with(**self.fixture.arguments, docker="/trusted/docker")
        self.assertEqual(len(fake.snapshots), 4)
        _, merged, summary, detail = fake.snapshots
        expected = tuple("statement-categories-"+name for name in probe.original.production.FIXTURES)
        expected += tuple("statement-extra-"+name for name in probe.extra.FIXTURES)
        for name in expected:
            self.assertEqual(merged["input/profiles/"+name+".profraw"], OPAQUE)
        self.assertEqual(merged["input/profiles/valid.profraw"], OPAQUE)
        self.assertEqual(merged["input/profiles/malformed.profraw"], b"\0")
        for staged in (summary, detail):
            self.assertEqual(staged["input/merged.profdata"], processing_data.MERGED)
            self.assertEqual(staged["input/bundled-definition-driver.coverage"], capture_data.parent_data.INSTRUMENTED)
            for name in ("main.rs", "statements.rs", "manifest.json"):
                self.assertEqual(staged["input/producer-src/"+name], (self.fixture.root/name).read_bytes())
            self.assertNotIn("input/profiles/valid.profraw", staged)
        self.assertEqual(result["measurement_status"], "measured-instrumented-thirteen-statement-fixtures")
        self.assertEqual(result["coverage"]["reported_function_group_line_coverage"]["found"], 3)
        self.assertEqual(result["lines"]["unique_file_lines"]["found"], 2)
        self.assertEqual(result["summary_correspondence"], "exact-normalized-bytes")
        self.assertEqual(result["mapping_completeness"], "not-established")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 8)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_source_and_llvm_before_tools_with_closed_override_surface(self):
        with patch.object(compiler, "_compiler_session", side_effect=AssertionError("before tools")), self.assertRaises(probe.ExtraMeasurementError):
            probe.probe_statement_extra_native_coverage(**(self.arguments | {"source_bundle_sha256": "invalid"}))
        with patch.object(probe.sources, "ROOT", self.fixture.root), patch.object(probe.base, "snapshot_llvm_tools", side_effect=probe.base.LLVMToolsError("private_marker")), patch.object(
            compiler, "_compiler_session", side_effect=AssertionError("before tools")
        ), self.assertRaises(probe.ExtraMeasurementError) as error:
            probe.probe_statement_extra_native_coverage(**self.arguments)
        self.assertNotIn("private_marker", str(error.exception))
        for key in ("source_override", "native_override", "profile_override", "report_override", "fixture", "command"):
            with self.assertRaises(TypeError):
                probe.probe_statement_extra_native_coverage(**self.arguments, **{key: "other"})

    def test_complete_expanded_owner_then_source_roles_parent_native_and_profiles_refuse_drift(self):
        saved = copy.deepcopy(self.captured)
        modes = ("schema", "source_bundle", "driver", "runtime", "sources", "scripts", "feature", "original", "prod-schema", "prod-source", "prod-driver", "prod-parent", "prod-sources", "prod-runtime", "prod-observations", "prod-scripts", "prod-feature", "observation", "profile", "mode", "case", "tools")
        for mode in modes:
            value = copy.deepcopy(saved)
            if mode in ("schema", "source_bundle", "driver", "runtime", "sources", "scripts"):
                value[mode] = {} if type(value[mode]) is dict else "other"
            elif mode == "feature":
                value["intrinsic_feature_context"] = "all-contexts"
            elif mode == "original":
                value["original"]["build"]["driver"]["sha256"] = "0"*64
            elif mode.startswith("prod-"):
                field = {"source": "source_bundle", "parent": "production", "feature": "intrinsic_feature_context"}.get(mode[5:], mode[5:])
                row = value["extra_production"]
                row[field] = {} if type(row[field]) is dict else "other"
            elif mode == "observation":
                value["extra_production"]["observations"]["scalar"]["import_policy"]["declaration_count"] = 0
            else:
                run = value["runtime"]["scalar"]
                if mode == "profile":
                    run["coverage_profiles"]["statement-extra-scalar"]["raw_profile"]["sha256"] = "0"*64
                elif mode == "mode":
                    run["schema"] = probe.original.SCHEMA
                elif mode == "case":
                    run["cases"] = {}
                else:
                    run["tools"][TOOL]["sha256"] = "0"*64
            with self.subTest(mode=mode), self.assertRaises(probe.ExtraMeasurementError):
                self.measure(captured=value)

    def test_extra_production_witness_and_own_policy_are_recomputed_despite_forged_peer(self):
        for failure in ("repeat", "std", "unreviewed"):
            value = copy.deepcopy(self.captured)
            case = "statement-extra-scalar"
            raw = extra_data.original.encode(extra_data.packet("scalar", failure))
            packet = probe.extra.production.statements.decode_statements(raw)
            if failure != "repeat":
                probe.extra.production.prior._intended(packet.context, "valid")
            row = compiler._case(case, (0, b"", b"", raw))
            value["extra_production"]["runtime"]["scalar"]["cases"][case] = copy.deepcopy(row)
            value["runtime"]["scalar"]["cases"][case] = row
            value["runtime"]["scalar"]["coverage_profiles"][case]["diagnostic"] = CoverageFrame(0, b"", b"", raw, OPAQUE).describe()
            with self.subTest(failure=failure), self.assertRaises(probe.ExtraMeasurementError):
                self.measure(captured=value)
        # A valid changed instrumented packet still cannot borrow production
        # policy or ordinal IDs to clear finite correspondence.
        case = "statement-extra-scalar"
        raw_value = extra_data.packet("scalar")
        raw_value["bodies"][0]["local_count"] = 3
        raw = extra_data.original.encode(raw_value)
        row = self.captured["runtime"]["scalar"]
        row["cases"][case] = compiler._case(case, (0, b"", b"", raw))
        row["coverage_profiles"][case]["diagnostic"] = CoverageFrame(0, b"", b"", raw, OPAQUE).describe()
        with self.assertRaises(probe.ExtraMeasurementError):
            self.measure()

    def test_actual_thirteen_profile_aggregate_boundary_and_one_byte_over(self):
        with patch.object(probe.sources, "ROOT", self.fixture.root):
            source = probe.sources.snapshot_producer_sources(expected_sha256=self.arguments["source_bundle_sha256"])
        selected = []
        for name, run in self.captured["original"]["runtime"].items():
            selected.append(("statement-categories-"+name, run))
        for name, run in self.captured["runtime"].items():
            selected.append(("statement-extra-"+name, run))
        for index, (case, run) in enumerate(selected):
            size = 512*1024 if index < 3 else 512*1024-9 if index == 3 else 1
            raw = b"p"*size
            row = run["cases"][case]
            streams = tuple(probe._stream(row["streams"][key], compiler.MAX_CAPTURE) for key in ("stdout", "stderr", "artifact"))
            run["coverage_profiles"][case] = {"raw_profile": capture_data.parent_data.stream(raw), "diagnostic": CoverageFrame(row["returncode"], *streams, raw).describe()}
        _, profiles = probe._profiles(self.captured, source, self.tools)
        self.assertEqual(len(profiles), 13)
        self.assertEqual(sum(map(len, profiles.values())), 2*1024*1024)
        case, run = selected[-1]
        row = run["cases"][case]
        streams = tuple(probe._stream(row["streams"][key], compiler.MAX_CAPTURE) for key in ("stdout", "stderr", "artifact"))
        run["coverage_profiles"][case] = {"raw_profile": capture_data.parent_data.stream(b"pp"), "diagnostic": CoverageFrame(row["returncode"], *streams, b"pp").describe()}
        with self.assertRaisesRegex(probe.ExtraMeasurementError, "aggregate"):
            probe._profiles(self.captured, source, self.tools)

    def test_each_processing_catalog_and_normalization_transport_teardown_control_refuses(self):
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
            with self.subTest(selected=selected), self.assertRaises(probe.ExtraMeasurementError):
                self.measure(tools=tools)
        for failure in ("control", "summary-drift", "malformed-export", "run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.ExtraMeasurementError) as error:
                self.measure(failure)
            self.assertNotIn("private_marker", str(error.exception))

    def test_thirteen_path_command_is_explicit_alias_free_and_old_roles_remain_closed(self):
        paths = tuple("/input/profiles/statement-categories-"+name+".profraw" for name in probe.original.production.FIXTURES)
        paths += tuple("/input/profiles/statement-extra-"+name+".profraw" for name in probe.extra.FIXTURES)
        self.assertEqual(compiler._profile_argv(probe.MERGE), ("/opt/coverage/bin/llvm-profdata", "merge", "--failure-mode=any", "--sparse", "--num-threads=1", *paths, "-o", "/out/merged.profdata"))
        self.assertNotIn("/input/profiles/valid.profraw", compiler._profile_argv(probe.MERGE))
        with self.assertRaises(compiler.CompilerError):
            compiler._rustc_argv(probe.MERGE)
        for mode in ("definition-coverage", "mir-coverage", "fixture-coverage", "resolver-coverage", "callee-coverage", "statement-coverage", "statement-extra-coverage"):
            with self.assertRaises(compiler.CompilerError):
                compiler._script(probe.MERGE, capture=mode)
        self.assertNotIn("RUSTC_BOOTSTRAP", compiler._script(probe.MERGE))
        self.assertNotIn("LLVM_PROFILE_FILE", compiler._script(probe.MERGE))


if __name__ == "__main__":
    unittest.main()
