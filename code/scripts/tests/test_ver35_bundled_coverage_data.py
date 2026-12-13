"""Invented two-file counts stay reported data despite perfect percentages."""

from __future__ import annotations

import dataclasses
import hashlib
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_producer_sources as source_data
import ver35_bundled_coverage_data as coverage
import ver35_native_coverage_lines as old_lines

# Literal protocol examples deliberately do not use the receiver's role or tag
# constants. Unequal sources/metrics distinguish weighted counts from averages.
MISSING = object()
SOURCES = {"main.rs": b"fn main() {}\n// two\n// three\n// four\n", "statements.rs": b"pub fn visit() {}"}


def record(name, *, functions=2, functions_hit=1, lines=4, lines_hit=3, rows=None):
    middle = b"" if rows is None else b"".join(f"DA:{line},{count}\n".encode() for line, count in rows)
    return (f"SF:/input/producer-src/{name}\nFNF:{functions}\nFNH:{functions_hit}\n".encode()+middle
            +f"BRF:0\nBRH:0\nLF:{lines}\nLH:{lines_hit}\nend_of_record\n".encode())


def fixture(detailed=False):
    return (record("main.rs", rows=((1, 0), (3, 7), (4, 1)) if detailed else None)
            +record("statements.rs", functions=1, functions_hit=1, lines=1, lines_hit=1, rows=((1, 0),) if detailed else None))


class BundledCoverageTests(unittest.TestCase):
    def check(self, raw=MISSING, *, detailed=False, sources=None):
        members = dict(SOURCES) if sources is None else sources
        value, members = source_data.fixture(members)
        manifest = source_data.encode(value)
        function = coverage.decode_bundled_lines if detailed else coverage.decode_bundled_summary
        return function(fixture(detailed) if raw is MISSING else raw, manifest=manifest, source_members=members,
                        expected_sha256=hashlib.sha256(manifest).hexdigest())

    def refuses(self, raw, *, detailed=False, sources=None):
        with self.assertRaises(coverage.BundledCoverageError) as error:
            self.check(raw, detailed=detailed, sources=sources)
        for private in ("fn main", "pub fn", "/input", "private_marker"):
            self.assertNotIn(private, str(error.exception))

    def test_two_fixed_records_normalize_and_weight_each_unit_before_division(self):
        summary, detail = self.check(), self.check(detailed=True)
        self.assertEqual(summary.report, fixture())
        self.assertEqual(summary.summary, fixture())
        self.assertEqual(detail.report, fixture(True))
        self.assertEqual(detail.summary, summary.report)
        self.assertEqual(tuple(row.name for row in detail.records), ("main.rs", "statements.rs"))
        self.assertEqual(detail.records[0].rows, ((1, 0), (3, 7), (4, 1)))
        self.assertEqual(detail.records[1].source, SOURCES["statements.rs"])
        self.assertEqual(detail.records[1].describe()["physical_lines"], 1)
        for value in (summary, detail):
            described = value.describe()
            self.assertEqual(described["reported_function_groups"], {"found": 3, "hit": 2, "basis_points": 6666})
            self.assertEqual(described["reported_function_group_line_coverage"], {"found": 5, "hit": 4, "basis_points": 8000})
            self.assertEqual(described["native_measurement"], "not-established")
            self.assertEqual(described["measurement_status"], "data-only")
            self.assertEqual(described["mapping_completeness"], "not-established")
            self.assertEqual(described["summary_reconciliation"], "not-established")
            self.assertEqual(described["eligibility"], "not-evaluated")
            with self.assertRaises(dataclasses.FrozenInstanceError):
                value.detailed = False
            with self.assertRaises(dataclasses.FrozenInstanceError):
                value.records[0].lines_hit = 4
        self.assertNotIn("unique_file_lines", summary.describe())
        self.assertEqual(detail.describe()["unique_file_lines"], {"found": 4, "hit": 2, "basis_points": 5000})
        self.assertEqual(detail.describe()["sources"]["main.rs"]["uncovered_mapped_lines"], [1])
        self.assertEqual(detail.describe()["sources"]["statements.rs"]["uncovered_mapped_lines"], [1])
        self.assertEqual(summary.describe()["summary_identity"], detail.describe()["summary_identity"])

    def test_overlapping_function_sums_can_exceed_physical_lines_without_equating_da(self):
        raw = record("main.rs", functions=2, functions_hit=2, lines=8, lines_hit=7, rows=((1, 0),))
        raw += record("statements.rs", functions=65536, functions_hit=0, lines=65536, lines_hit=0, rows=((1, 2**64-1),))
        result = self.check(raw, detailed=True)
        self.assertEqual(result.records[0].lines_found, 8)
        self.assertEqual(result.records[0].describe()["physical_lines"], 4)
        self.assertEqual(result.describe()["unique_file_lines"]["found"], 2)
        self.assertEqual(result.describe()["reported_function_group_line_coverage"]["found"], 65544)
        # Preserved legacy profiles still use their original single-source
        # contract and differ on overlap. The new role must not be relabeled
        # into either old profile to acquire their meaning.
        old = b"SF:/input/definition-driver.rs\nFNF:2\nFNH:1\nDA:1,1\nBRF:0\nBRH:0\nLF:2\nLH:1\nend_of_record\n"
        with self.assertRaises(old_lines.NativeLinesError):
            old_lines.decode_native_lines(old, source=b"a\nb\n")
        self.assertEqual(len(old_lines.decode_llvm_file_lines(old, source=b"a\nb\n").rows), 1)
        for function in (old_lines.decode_native_lines, old_lines.decode_llvm_file_lines):
            with self.assertRaises(old_lines.NativeLinesError):
                function(fixture(True), source=SOURCES["main.rs"])

    def test_source_bundle_admission_precedes_report_parsing_and_retains_immutable_bytes(self):
        value, members = source_data.fixture(dict(SOURCES))
        manifest = source_data.encode(value)
        pin = hashlib.sha256(manifest).hexdigest()
        for raw, changed, expected in ((manifest, members, "0"*64), (manifest, members | {"extra.rs": b"x"}, pin),
                                        (manifest, members | {"main.rs": b"private_marker"}, pin), (b"private_marker", members, pin)):
            with patch.object(coverage, "_record", side_effect=AssertionError("source first")), self.assertRaises(coverage.BundledCoverageError):
                coverage.decode_bundled_lines(fixture(True), manifest=raw, source_members=changed, expected_sha256=expected)
        with patch("builtins.open", side_effect=AssertionError("no file")), patch("subprocess.Popen", side_effect=AssertionError("no process")):
            result = coverage.decode_bundled_lines(fixture(True), manifest=manifest, source_members=members, expected_sha256=pin)
        members["main.rs"] = b"later inert replacement"
        self.assertEqual(result.records[0].source, SOURCES["main.rs"])
        self.assertEqual(result.source_bundle.members[0].payload, SOURCES["main.rs"])
        for key in ("source_path", "profile", "backend", "native_override", "report_override"):
            with self.assertRaises(TypeError):
                coverage.decode_bundled_lines(fixture(True), manifest=manifest, source_members=members, expected_sha256=pin, **{key: "other"})

    def test_exact_record_cardinality_roles_order_and_canonical_framing(self):
        for detailed in (False, True):
            raw = fixture(detailed)
            split = raw.index(b"SF:/input/producer-src/statements.rs")
            first, second = raw[:split], raw[split:]
            for changed in (first, second, first+first, second+first, raw+second, raw[:-1], raw+b"\n", raw+b"private_marker", b"prefix\n"+raw,
                            raw.replace(b"\n", b"\r\n"), raw.replace(b"main.rs", b"../main.rs"), raw.replace(b"main.rs", b"definition-driver.rs"),
                            raw.replace(b"end_of_record", b"unknown", 1), raw.replace(b"FNF:2\n", b"FNF:2\nTN:unknown\n", 1)):
                with self.subTest(detailed=detailed, changed=changed[:48]):
                    self.refuses(changed, detailed=detailed)
        self.refuses(fixture(True))
        self.refuses(fixture(), detailed=True)

    def test_summary_counter_encoding_range_zero_branch_and_independent_bounds(self):
        raw = fixture()
        for old, new in ((b"FNF:2", b"FNF:0"), (b"FNF:2", b"FNF:65537"), (b"FNF:2", b"FNF:02"),
                         (b"FNF:2", b"FNF:-1"), (b"FNF:2", b"FNF:1.0"), (b"FNF:2", b"FNF:true"),
                         (b"FNF:2", b"FNF:4294967296"), (b"FNH:1", b"FNH:3"), (b"FNH:1", b"FNH:+1"),
                         (b"LF:4", b"LF:0"), (b"LF:4", b"LF:9"), (b"LH:3", b"LH:5"),
                         (b"BRF:0", b"BRF:1"), (b"BRH:0", b"BRH:1"), (b"LF:4", b"FNDA:4")):
            self.refuses(raw.replace(old, new, 1))
        # Real role-size/function-group bounds admit the largest uint32 LF:
        # 65536 groups *65536 physical lines exceeds uint32 by exactly one.
        members = {"main.rs": b"\n"*65536, "statements.rs": b"x"}
        large = record("main.rs", functions=65536, functions_hit=65536, lines=2**32-1, lines_hit=2**32-1)
        large += record("statements.rs", functions=1, functions_hit=0, lines=1, lines_hit=0)
        self.assertEqual(self.check(large, sources=members).records[0].lines_found, 2**32-1)
        self.refuses(large.replace(b"LF:4294967295", b"LF:4294967296"), sources=members)

    def test_da_encoding_order_physical_bounds_and_uint64_execution_counts(self):
        raw = fixture(True)
        for new in (b"DA:0,0", b"DA:01,0", b"DA:1,-1", b"DA:1,+1", b"DA:1,01", b"DA:1,1.0", b"DA:1,true",
                    b"DA:5,0", b"DA:1,18446744073709551616", b"DA:1,0,checksum", b"FNDA:1,0", b"BRDA:1,0,0,0"):
            self.refuses(raw.replace(b"DA:1,0", new, 1), detailed=True)
        for replacement in (b"DA:1,0\nDA:1,1\n", b"DA:4,0\nDA:3,1\n", b"", b"DA:1,0\nSF:/private_marker\n"):
            self.refuses(raw.replace(b"DA:1,0\nDA:3,7\nDA:4,1\n", replacement, 1), detailed=True)
        self.assertEqual(self.check(raw.replace(b"DA:1,0", b"DA:1,18446744073709551615", 1), detailed=True).records[0].rows[0][1], 2**64-1)

    def test_real_row_and_byte_limits_with_boundary_positive_not_lowered_constants(self):
        members = {"main.rs": b"a\n"*4097, "statements.rs": b"b\n"*4097}
        rows = tuple((index, index % 2) for index in range(1, 4097))
        raw = record("main.rs", lines=4096, rows=rows)+record("statements.rs", lines=4096, rows=rows)
        result = self.check(raw, detailed=True, sources=members)
        self.assertEqual(result.describe()["unique_file_lines"]["found"], 8192)
        extra = record("main.rs", lines=4096, rows=(*rows, (4097, 1)))+record("statements.rs", rows=((1, 1),))
        self.refuses(extra, detailed=True, sources=members)
        self.refuses(raw.replace(b"DA:1,1\n", b"DA:1,1\nDA:1,1\n", 1), detailed=True, sources=members)
        for detailed, limit in ((False, 2048), (True, 512*1024)):
            for invalid in (None, bytearray(fixture(detailed)), True, b"", b"x"*(limit+1), b"\n"*limit):
                self.refuses(invalid, detailed=detailed)


if __name__ == "__main__":
    unittest.main()
