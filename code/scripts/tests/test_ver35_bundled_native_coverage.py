"""Isolated tools and exact exports still cannot authenticate mapping or effects."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_statement_coverage as captured_data
import ver35_bundled_native_coverage as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import TOOL
from test_ver35_llvm_probe import LIBRARY, SNAPSHOT
from test_ver35_native_coverage_probe import MERGED
from ver35_coverage_frame import CoverageFrame
from ver35_process import ToolResult

compiler = probe.compiler


def report(detailed=False, *, drift=False):
    return (b"SF:/input/producer-src/main.rs\nFNF:2\nFNH:1\n"+(b"DA:1,0\n" if detailed else b"")
            +b"BRF:0\nBRH:0\nLF:2\nLH:1\nend_of_record\n"
            +b"SF:/input/producer-src/statements.rs\nFNF:1\nFNH:1\n"+(b"DA:1,1\n" if detailed else b"")
            +b"BRF:0\nBRH:0\nLF:1\n"+(b"LH:0\n" if drift else b"LH:1\n")+b"end_of_record\n")


class ProcessingDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            case = argv[argv.index("--name")+1].removeprefix(self.name+"-")
            if case in probe.llvm.CASES:
                value = frame(stdout=compiler.LLVM_VERSION, artifact=b"")
            elif case == probe.MERGE:
                value = frame(artifact=MERGED)
            elif case in probe.EXPORTS:
                raw = report(case == probe.EXPORTS[1], drift=self.failure == "summary-drift" and case == probe.EXPORTS[1])
                if self.failure == "malformed-export":
                    raw = b"private_marker"
                value = frame(stdout=raw, artifact=b"")
            else:
                stderr = compiler.LLVM_MISSING_REFUSAL if case.endswith("missing") else compiler.LLVM_MALFORMED_REFUSAL
                value = frame(1, stderr=b"unrelated failure" if self.failure == "control" else stderr, artifact=b"")
            return ToolResult(0, value, b"")
        value = super().__call__(argv, **kwargs)
        if argv[2] == "import":
            self.snapshots.append(dict(self.staged))
        return value


class BundledMeasurementTests(unittest.TestCase):
    def setUp(self):
        self.fixture = captured_data.StatementCoverageTests()
        self.fixture.setUp()
        self.addCleanup(self.fixture.doCleanups)
        self.captured = self.fixture.capture()[0]
        self.arguments = self.fixture.arguments | {"llvm_pins": "/trusted-llvm-pins", "llvm_root": "/trusted-llvm"}
        self.tools = copy.deepcopy(captured_data.original.TOOLS) | {"/"+probe.llvm.LIBRARY: probe._identity(LIBRARY)}
        self.payloads = dict(captured_data.original.RUNTIME) | {probe.llvm.LIBRARY: LIBRARY}
        for build in (self.captured["build"], self.captured["production"]["build"]):
            build["tools"] |= {"/"+probe.llvm.LIBRARY: probe._identity(LIBRARY)}
        for owner in (self.captured, self.captured["production"]):
            for run in owner["runtime"].values():
                run["tools"] = copy.deepcopy(self.tools)

    def measure(self, failure=None, tools=None, captured=None):
        fake = ProcessingDocker(failure)
        with patch.object(probe.sources, "ROOT", self.fixture.root), patch.object(probe, "snapshot_llvm_tools", return_value=SNAPSHOT) as llvm, patch.object(
            probe.capture, "probe_statement_coverage", return_value=self.captured if captured is None else captured
        ) as owned, patch.object(compiler, "run_trusted_tool", fake), patch.object(
            compiler, "_toolchain_bundle", side_effect=tools or (lambda *_a, **_k: (dict(self.payloads), copy.deepcopy(self.tools)))
        ):
            result = probe.probe_bundled_native_coverage(**self.arguments, docker="/trusted/docker")
        return result, fake, llvm, owned

    def test_four_owned_processing_roots_keep_exact_inputs_and_distinct_reported_units(self):
        result, fake, llvm, owned = self.measure()
        llvm.assert_called_once_with("/trusted-llvm-pins", artifact_root="/trusted-llvm")
        owned.assert_called_once_with(**self.fixture.arguments, docker="/trusted/docker")
        self.assertEqual(len(fake.snapshots), 4)
        versioned, merged, summary, detail = fake.snapshots
        self.assertNotIn("input/merged.profdata", versioned)
        for name in probe.capture.production.FIXTURES:
            self.assertEqual(merged["input/profiles/statement-categories-"+name+".profraw"], captured_data.OPAQUE)
        self.assertEqual(merged["input/profiles/valid.profraw"], captured_data.OPAQUE)
        self.assertEqual(merged["input/profiles/malformed.profraw"], b"\0")
        self.assertNotIn("input/profiles/missing.profraw", merged)
        for staged in (summary, detail):
            self.assertEqual(staged["input/merged.profdata"], MERGED)
            self.assertEqual(staged["input/bundled-definition-driver.coverage"], captured_data.INSTRUMENTED)
            for name in ("main.rs", "statements.rs", "manifest.json"):
                self.assertEqual(staged["input/producer-src/"+name], (self.fixture.root/name).read_bytes())
            self.assertNotIn("input/profiles/valid.profraw", staged)
        self.assertEqual(result["measurement_status"], "measured-instrumented-fixed-statement-fixtures")
        self.assertEqual(result["coverage"]["reported_function_group_line_coverage"]["found"], 3)
        self.assertEqual(result["lines"]["unique_file_lines"]["found"], 2)
        self.assertEqual(result["summary_correspondence"], "exact-normalized-bytes")
        self.assertEqual(result["mapping_completeness"], "not-established")
        self.assertEqual(result["other_producer_modes"], "not-measured")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 8)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_source_and_llvm_admission_precede_tools_and_public_overrides_refuse(self):
        with patch.object(compiler, "_compiler_session", side_effect=AssertionError("before tools")), self.assertRaises(probe.BundledMeasurementError):
            probe.probe_bundled_native_coverage(**(self.arguments | {"source_bundle_sha256": "invalid"}))
        with patch.object(probe.sources, "ROOT", self.fixture.root), patch.object(probe, "snapshot_llvm_tools", side_effect=probe.LLVMToolsError("private_marker")), patch.object(
            compiler, "_compiler_session", side_effect=AssertionError("before tools")
        ), self.assertRaises(probe.BundledMeasurementError) as error:
            probe.probe_bundled_native_coverage(**self.arguments)
        self.assertNotIn("private_marker", str(error.exception))
        for name in ("source_path", "native_override", "profile_override", "report_override", "command", "capture", "fixture"):
            with self.assertRaises(TypeError):
                probe.probe_bundled_native_coverage(**self.arguments, **{name: "other"})

    def test_owned_source_bytes_are_retained_when_pathnames_change_before_processing(self):
        original = compiler._compiler_session
        retained = {name: (self.fixture.root/name).read_bytes() for name in ("main.rs", "statements.rs", "manifest.json")}
        changed = False

        def replace_paths(*args, **kwargs):
            nonlocal changed
            if not changed:
                changed = True
                for name in retained:
                    (self.fixture.root/name).write_bytes(b"later inert path replacement")
            return original(*args, **kwargs)

        # The injected capture owner retains its original complete input
        # context; this isolates this owner's export-retention boundary. A real
        # fresh capture re-admits its own paths and would refuse replacement.
        with patch.object(compiler, "_compiler_session", side_effect=replace_paths):
            _, fake, _, _ = self.measure()
        self.assertTrue(changed)
        for staged in fake.snapshots[2:]:
            for name, raw in retained.items():
                self.assertEqual(staged["input/producer-src/"+name], raw)

    def test_capture_owner_build_source_native_fixture_script_profile_contexts_re_admitted(self):
        saved = copy.deepcopy(self.captured)
        for mode in ("schema", "source_bundle", "driver", "runtime", "fixtures", "scripts", "feature", "production", "native", "metadata", "llvm", "library", "tools", "case", "profile", "profile-schema", "same-native"):
            value = copy.deepcopy(saved)
            if mode in ("schema", "source_bundle", "driver", "runtime", "fixtures", "scripts"):
                value[mode] = {} if type(value[mode]) is dict else "other"
            elif mode == "feature":
                value["intrinsic_feature_context"] = "all-contexts"
            elif mode == "production":
                value["production"]["schema"] = "other"
            elif mode == "native":
                value["build"]["driver"]["sha256"] = "0"*64
            elif mode in ("metadata", "llvm"):
                value["build"]["metadata" if mode == "metadata" else "llvm_linker_input"] = {}
            elif mode == "library":
                for build in (value["build"], value["production"]["build"]):
                    build["tools"]["/"+probe.llvm.LIBRARY]["sha256"] = "0"*64
            elif mode in ("tools", "case", "profile", "profile-schema"):
                row = value["runtime"]["valid"]
                if mode == "tools":
                    row["tools"] = {}
                elif mode == "case":
                    row["cases"] = {}
                elif mode == "profile-schema":
                    row["schema"] = "old-profile"
                else:
                    row["coverage_profiles"]["statement-categories-valid"]["raw_profile"]["sha256"] = "0"*64
            else:
                value["build"]["cases"][probe.builder.INSTRUMENTED] = copy.deepcopy(value["production"]["build"]["cases"][probe.builder.PRODUCTION])
                value["build"]["driver"] = value["production"]["driver"]
            with self.subTest(mode=mode), self.assertRaises(probe.BundledMeasurementError):
                self.measure(captured=value)

    def test_valid_but_changed_ordinary_peer_cannot_borrow_policy_or_context(self):
        row = self.captured["runtime"]["valid"]
        case = "statement-categories-valid"
        original_row = row["cases"][case]
        payload = captured_data.original.packet()
        payload["bodies"][0]["local_count"] = 3
        raw = captured_data.original.encode(payload)
        row["cases"][case] = compiler._case(case, (0, b"", b"", raw))
        profile = row["coverage_profiles"][case]
        profile["diagnostic"] = CoverageFrame(0, b"", b"", raw, captured_data.OPAQUE).describe()
        self.assertNotEqual(original_row, row["cases"][case])
        with self.assertRaises(probe.BundledMeasurementError):
            self.measure()

    def test_real_aggregate_profile_boundary_is_distinct_from_per_profile_bounds(self):
        # Obtain the actual owned snapshot through its normal host admission.
        with patch.object(probe.sources, "ROOT", self.fixture.root):
            source = probe.sources.snapshot_producer_sources(expected_sha256=self.arguments["source_bundle_sha256"])
        names = tuple(probe.capture.production.FIXTURES)
        for index, name in enumerate(names):
            size = 512*1024 if index < 3 else 512*1024-6 if index == 3 else 1
            raw = b"p"*size
            case = "statement-categories-"+name
            run = self.captured["runtime"][name]
            row = run["cases"][case]
            streams = tuple(probe._stream(row["streams"][key], compiler.MAX_CAPTURE) for key in ("stdout", "stderr", "artifact"))
            run["coverage_profiles"][case] = {"raw_profile": captured_data.stream(raw), "diagnostic": CoverageFrame(row["returncode"], *streams, raw).describe()}
        _, profiles = probe._profiles(self.captured, source, self.tools)
        self.assertEqual(sum(map(len, profiles.values())), 2*1024*1024)
        name = names[-1]
        case = "statement-categories-"+name
        run = self.captured["runtime"][name]
        row = run["cases"][case]
        streams = tuple(probe._stream(row["streams"][key], compiler.MAX_CAPTURE) for key in ("stdout", "stderr", "artifact"))
        run["coverage_profiles"][case] = {"raw_profile": captured_data.stream(b"pp"), "diagnostic": CoverageFrame(row["returncode"], *streams, b"pp").describe()}
        with self.assertRaisesRegex(probe.BundledMeasurementError, "aggregate"):
            probe._profiles(self.captured, source, self.tools)

    def test_exact_runtime_fields_argv_streams_status_and_staged_catalog_refuse_drift(self):
        original = compiler._compiler_session
        for mode in ("type", "extra", "tools", "shared-tools", "cases", "argv", "status", "stream"):
            def drift(*args, mode=mode, **kwargs):
                value = original(*args, **kwargs)
                if mode == "type":
                    return None
                if mode == "extra":
                    value["authority"] = "invented"
                elif mode in ("tools", "cases"):
                    value[mode] = {}
                elif mode == "shared-tools":
                    value["tools"][TOOL]["sha256"] = "0"*64
                elif mode == "argv":
                    value["invocations"][probe.llvm.CASES[0]] = ["unreviewed"]
                elif mode == "status":
                    value["cases"][probe.llvm.CASES[0]]["returncode"] = False
                else:
                    value["cases"][probe.llvm.CASES[0]]["streams"]["stdout"]["sha256"] = "0"*64
                return value
            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=drift), self.assertRaises(probe.BundledMeasurementError):
                self.measure()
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
            with self.subTest(selected=selected), self.assertRaises(probe.BundledMeasurementError):
                self.measure(tools=tools)

    def test_controls_summary_detail_transport_and_teardown_failures_do_not_measure(self):
        for failure in ("control", "summary-drift", "malformed-export", "run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.BundledMeasurementError) as error:
                self.measure(failure)
            self.assertNotIn("private_marker", str(error.exception))

    def test_new_commands_are_closed_and_excluded_from_every_capture_selector(self):
        argv = compiler._profile_argv(probe.MERGE)
        expected = tuple("/input/profiles/statement-categories-"+name+".profraw" for name in probe.capture.production.FIXTURES)
        self.assertEqual(argv, ("/opt/coverage/bin/llvm-profdata", "merge", "--failure-mode=any", "--sparse", "--num-threads=1",
                                *expected, "-o", "/out/merged.profdata"))
        self.assertNotIn("/input/profiles/valid.profraw", argv)
        for case in (probe.MERGE, *probe.EXPORTS):
            with self.assertRaises(compiler.CompilerError):
                compiler._rustc_argv(case)
            for mode in ("definition-coverage", "mir-coverage", "fixture-coverage", "resolver-coverage", "callee-coverage", "statement-coverage"):
                with self.assertRaises(compiler.CompilerError):
                    compiler._script(case, capture=mode)
            self.assertNotIn("LLVM_PROFILE_FILE", compiler._script(case))
            self.assertNotIn("RUSTC_BOOTSTRAP", compiler._script(case))
        for case in probe.EXPORTS:
            self.assertEqual(compiler._profile_argv(case)[-3:], ("/input/bundled-definition-driver.coverage", "/input/producer-src/main.rs", "/input/producer-src/statements.rs"))


if __name__ == "__main__":
    unittest.main()
