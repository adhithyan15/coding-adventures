"""Detailed measured lines still confer no production/effects authority."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_native_coverage_probe as fixtures
import ver35_native_line_probe as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_llvm_probe import SNAPSHOT
from ver35_process import ToolResult

compiler = probe.compiler


def detail(*, hits=6, mapped=12, summary_hits=None):
    rows = b"".join(f"DA:{line},{int(line <= hits)}\n".encode() for line in range(1, mapped+1))
    summary = fixtures.SUMMARY.replace(b"LH:6", f"LH:{hits if summary_hits is None else summary_hits}".encode())
    return summary.replace(b"BRF:0\n", rows+b"BRF:0\n")


class LineDocker(FakeDocker):
    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            payload = b"bad detail" if self.failure == "detail" else detail(hits=5 if self.failure == "summary-drift" else 6)
            if self.failure == "overlap":
                payload = detail(hits=3, mapped=6, summary_hits=6)
            return ToolResult(0, frame(stdout=payload, artifact=b""), b"")
        return super().__call__(argv, **kwargs)


class NativeLineProbeTests(unittest.TestCase):
    def setUp(self):
        fixture = fixtures.NativeCoverageProbeTests()
        fixture.setUp()
        self.addCleanup(fixture.doCleanups)
        self.fixture, self.arguments = fixture, fixture.arguments
        self.measured = {"fixtures": fixture.captured, "versions": fixture.versioned,
                         "merge": {"cases": {"llvm-profile-merge": compiler._case("llvm-profile-merge", (0, b"", b"", fixtures.MERGED))}},
                         "export": {"cases": {"llvm-coverage-export": compiler._case("llvm-coverage-export", (0, fixtures.SUMMARY, b"", b""))}}}

    def run_probe(self, failure=None):
        fake = LineDocker(failure)
        with patch.object(probe.builder, "DEFINITION_SOURCE", self.fixture.source), patch.object(
            probe, "snapshot_llvm_tools", return_value=SNAPSHOT
        ), patch.object(probe.summary, "probe_native_coverage", return_value=self.measured), patch.object(
            compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(self.fixture.payloads), copy.deepcopy(self.fixture.tools))
        ), patch.object(compiler, "run_trusted_tool", fake):
            result = probe.probe_native_lines(**self.arguments, docker="/trusted/docker")
        return result, fake

    def test_one_separate_fixed_detail_export_owns_retained_source_profile_and_elf(self):
        result, fake = self.run_probe()
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 1)
        self.assertEqual(fake.staged["input/definition-driver.rs"], self.fixture.raw_source)
        self.assertEqual(fake.staged["input/definition-driver.coverage"], fixtures.INSTRUMENTED)
        self.assertEqual(fake.staged["input/merged.profdata"], fixtures.MERGED)
        self.assertEqual(result["lines"]["uncovered_mapped_lines"], [7, 8, 9, 10, 11, 12])
        self.assertEqual(result["measurement_status"], "measured-instrumented-source-lines")
        self.assertEqual(result["lines"]["measurement_status"], "data-only")
        self.assertEqual(result["production_artifact_coverage"], "not-established")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_fixed_command_differs_from_summary_only_in_closed_export_detail_option(self):
        old = compiler._profile_argv("llvm-coverage-export")
        new = compiler._profile_argv(probe.CASE)
        self.assertEqual(tuple("--summary-only" if token == "--skip-functions" else token for token in new), old)
        self.assertIn("LD_LIBRARY_PATH=", compiler._script(probe.CASE))
        self.assertNotIn("RUSTC_BOOTSTRAP", compiler._script(probe.CASE))
        with self.assertRaises(compiler.CompilerError):
            compiler._rustc_argv(probe.CASE)
        with self.assertRaises(compiler.CompilerError):
            compiler._script(probe.CASE, capture="definition-coverage")
        with self.assertRaises(TypeError):
            probe.probe_native_lines(**self.arguments, report_override=detail())

    def test_overlapping_function_metrics_remain_separate_unreconciled_data(self):
        result, _ = self.run_probe("overlap")
        self.assertEqual(result["lines"]["function_group_line_coverage"], {"found": 12, "hit": 6, "basis_points": 5000})
        self.assertEqual(result["lines"]["unique_file_line_coverage"], {"found": 6, "hit": 3, "basis_points": 5000})
        self.assertEqual(result["summary_correspondence"], "exact-normalized-bytes")
        self.assertEqual(result["mapping_completeness"], "not-established")
        self.assertEqual(result["summary_reconciliation"], "not-established")
        self.assertEqual(result["eligibility"], "not-evaluated")

    def test_source_and_pinned_inputs_refuse_before_summary_or_detail_tools(self):
        self.arguments["source_sha256"] = "b"*64
        with self.assertRaises(probe.NativeLineProbeError):
            self.run_probe()
        self.arguments["source_sha256"] = probe._identity(self.fixture.raw_source)["sha256"]
        self.fixture.source.unlink()
        with self.assertRaises(probe.NativeLineProbeError):
            self.run_probe()
        self.fixture.source.write_bytes(self.fixture.raw_source)
        with patch.object(probe.builder, "DEFINITION_SOURCE", self.fixture.source), patch.object(
            probe, "snapshot_llvm_tools", side_effect=probe.LLVMToolsError("fixed")
        ), patch.object(probe.summary, "probe_native_coverage", side_effect=AssertionError("admission before tools")), self.assertRaises(probe.NativeLineProbeError):
            probe.probe_native_lines(**self.arguments)

    def test_source_driver_profile_and_new_catalog_cannot_inherit_owned_summary_context(self):
        original = copy.deepcopy(self.measured)
        for mode in ("source", "driver", "catalog", "profile", "empty-profile", "projection"):
            self.measured = copy.deepcopy(original)
            if mode == "source":
                self.measured["fixtures"]["build"]["source"]["sha256"] = "b"*64
            elif mode == "driver":
                self.measured["fixtures"]["driver"]["sha256"] = "b"*64
            elif mode == "catalog":
                self.measured["versions"]["llvm_inputs"] = {}
            elif mode == "profile":
                self.measured["merge"]["cases"]["llvm-profile-merge"]["streams"]["artifact"]["sha256"] = "b"*64
            elif mode == "empty-profile":
                self.measured["merge"]["cases"]["llvm-profile-merge"]["streams"]["artifact"] = fixtures.stream(b"")
            else:
                self.measured["fixtures"]["build"]["cases"][probe.summary.capture.BUILD]["native_projection"]["length"] = 1
            with self.subTest(mode=mode), self.assertRaises(probe.NativeLineProbeError):
                self.run_probe()

    def test_internally_valid_changed_summary_or_runtime_context_still_refuses(self):
        with self.assertRaises(probe.NativeLineProbeError):
            self.run_probe("summary-drift")
        self.measured["versions"]["tools"] = {}
        with self.assertRaises(probe.NativeLineProbeError):
            self.run_probe()

    def test_export_transport_budget_and_specific_success_shape_are_independent(self):
        for values in ((1, detail(), b"", b""), (0, detail(), b"warning", b""), (0, detail(), b"", b"extra"),
                       (0, b"", b"", b""), (0, b"x"*(256*1024+1), b"", b"")):
            with self.assertRaises(compiler.CompilerError):
                compiler._case(probe.CASE, values)
        compiler._case(probe.CASE, (0, b"x"*(256*1024), b"", b""))
        # Exact transport budget is still only case shape; the independent
        # detailed receiver rejects unsupported content before measurement.
        for failure in ("detail", "run", "framing", "export-status", "remaining", "identity", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.NativeLineProbeError):
                self.run_probe(failure)


if __name__ == "__main__":
    unittest.main()
