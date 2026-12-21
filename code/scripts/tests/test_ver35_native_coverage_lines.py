"""Reported mapped lines remain data even when internally perfect."""

from __future__ import annotations

import dataclasses
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_native_coverage_lines as lines

SOURCE = b"// fixed trusted source\n"*12


def report(rows=((2, 0), (4, 7), (8, 0), (12, 1)), *, found=None, hit=None):
    count = len(rows) if found is None else found
    executed = sum(value > 0 for _, value in rows) if hit is None else hit
    return (b"SF:/input/definition-driver.rs\nFNF:2\nFNH:1\n"
            + b"".join(f"DA:{line},{value}\n".encode() for line, value in rows)
            + f"BRF:0\nBRH:0\nLF:{count}\nLH:{executed}\nend_of_record\n".encode())


class NativeCoverageLinesTests(unittest.TestCase):
    def test_exact_sorted_report_and_normalized_summary_preserve_uncovered_mapped_lines(self):
        raw = report()
        result = lines.decode_native_lines(raw, source=SOURCE)
        self.assertEqual(result.report, raw)
        self.assertEqual(result.rows, ((2, 0), (4, 7), (8, 0), (12, 1)))
        self.assertNotIn(b"DA:", result.summary.summary)
        self.assertEqual(result.summary.lines_found, 4)
        self.assertEqual(result.summary.lines_hit, 2)
        description = result.describe()
        self.assertEqual(description["uncovered_mapped_lines"], [2, 8])
        self.assertEqual(description["reported_mapped_lines"], 4)
        self.assertEqual(description["reported_hit_lines"], 2)
        self.assertEqual(description["measurement_status"], "data-only")
        self.assertEqual(description["branch_coverage"], "unmeasured")
        self.assertEqual(description["eligibility"], "not-evaluated")
        self.assertNotEqual(description["identity"], description["summary_identity"])
        with self.assertRaises(dataclasses.FrozenInstanceError):
            result.rows = ()

    def test_exact_byte_and_source_types_and_bounds(self):
        for raw in (None, True, bytearray(report()), b"", b"x"*(lines.MAX_BYTES+1)):
            with self.subTest(raw=type(raw)), self.assertRaises(lines.NativeLinesError):
                lines.decode_native_lines(raw, source=SOURCE)
        for source in (None, bytearray(SOURCE), b"", b"\0", b"\xff", b"\n"*(64*1024+1)):
            with self.subTest(source=type(source)), self.assertRaises(lines.NativeLinesError):
                lines.decode_native_lines(report(), source=source)
        large_source = b"\n"*(64*1024)
        result = lines.decode_native_lines(report(((65536, 1),)), source=large_source)
        self.assertEqual(result.rows, ((65536, 1),))

    def test_exact_records_order_source_function_branch_and_framing(self):
        raw = report()
        mutations = [raw[:-1], raw+b"\n", raw+b"private suffix", raw.replace(b"\n", b"\r\n"),
                     raw.replace(b"SF:/input/definition-driver.rs", b"SF:/private/other.rs"),
                     raw.replace(b"FNF:2\n", b"FNF:02\n"), raw.replace(b"FNF:2\n", b"FNH:1\n"),
                     raw.replace(b"DA:2,0\n", b"FN:2,unknown\n"),
                     raw.replace(b"DA:2,0\n", b"FNDA:0,unknown\n"),
                     raw.replace(b"DA:2,0\n", b"BRDA:2,0,0,0\n"),
                     raw.replace(b"DA:2,0\n", b"DA:2,0,checksum\n"),
                     raw.replace(b"BRF:0\n", b"BRF:1\n"), raw.replace(b"BRH:0\n", b"BRH:1\n"),
                     raw.replace(b"DA:2,0\n", b"SF:/input/definition-driver.rs\n"),
                     raw.replace(b"end_of_record", b"unknown"),
                     raw.replace(b"FNH:1\nDA:2,0\n", b"DA:2,0\nFNH:1\n")]
        for changed in mutations:
            with self.subTest(changed=changed[:32]), self.assertRaises(lines.NativeLinesError):
                lines.decode_native_lines(changed, source=SOURCE)

    def test_line_and_count_canonical_tokens_order_and_uint64_boundaries(self):
        raw = report()
        for token in (b"DA:0,0", b"DA:02,0", b"DA:+2,0", b"DA: 2,0", b"DA:2,00", b"DA:2,+0", b"DA:2,-1",
                      b"DA:2, 0", b"DA:2,1.0", b"DA:2,1e0", b"DA:13,0", b"DA:10000000000,0",
                      b"DA:2,18446744073709551616", b"DA:2,100000000000000000000"):
            with self.subTest(token=token), self.assertRaises(lines.NativeLinesError):
                lines.decode_native_lines(raw.replace(b"DA:2,0", token), source=SOURCE)
        for rows in (((2, 0), (2, 1)), ((4, 0), (2, 1))):
            with self.assertRaises(lines.NativeLinesError):
                lines.decode_native_lines(report(rows), source=SOURCE)
        result = lines.decode_native_lines(report(((1, 0), (2, 2**64-1))), source=SOURCE)
        self.assertEqual(result.rows[-1][1], 2**64-1)

    def test_total_and_positive_line_counts_must_equal_independent_summary(self):
        for found, hit in ((3, 2), (5, 2), (4, 1), (4, 3)):
            with self.subTest(found=found, hit=hit), self.assertRaises(lines.NativeLinesError):
                lines.decode_native_lines(report(found=found, hit=hit), source=SOURCE)
        with self.assertRaises(lines.NativeLinesError):
            lines.decode_native_lines(report(()), source=SOURCE)

    def test_mapped_row_and_transport_caps_apply_at_exact_boundaries(self):
        rows = tuple((n, 0) for n in range(1, 4097))
        maximum = report(rows)
        over = report(rows+((4097, 0),))
        self.assertLess(len(over), lines.MAX_BYTES)
        for decoder in (lines.decode_native_lines, lines.decode_llvm_file_lines):
            self.assertEqual(decoder(maximum, source=b"\n"*4097).rows, rows)
            with self.assertRaisesRegex(lines.NativeLinesError, "^native line report row budget differs$"):
                decoder(over, source=b"\n"*4097)
            # This is a byte-admission boundary, not complete acceptance:
            # complete valid reports are bounded more tightly by rows/tokens.
            # The exact-size malformed payload reaches the framing guard;
            # one more byte must instead fail the earlier transport guard.
            transport = b"x"*(256*1024)
            with self.assertRaisesRegex(lines.NativeLinesError, "^native line report row budget differs$"):
                decoder(transport, source=SOURCE)
            with self.assertRaisesRegex(lines.NativeLinesError, "^native line report bytes refused$"):
                decoder(transport+b"x", source=SOURCE)

    def test_fabricated_perfect_data_has_no_native_source_or_release_authority(self):
        result = lines.decode_native_lines(report(((1, 1), (2, 1))).replace(b"FNH:1", b"FNH:2"), source=SOURCE)
        description = result.describe()
        self.assertEqual(description["uncovered_mapped_lines"], [])
        self.assertEqual(description["reported_line_basis_points"], 10000)
        self.assertEqual(description["reported_function_basis_points"], 10000)
        self.assertEqual(description["measurement_status"], "data-only")
        self.assertEqual(description["instrumented_artifact_binding"], "not-established")
        self.assertEqual(description["production_artifact_coverage"], "not-established")
        self.assertEqual(description["measurement_origin"], "not-authenticated")
        self.assertEqual(description["eligibility"], "not-evaluated")
        with self.assertRaises(lines.NativeLinesError) as error:
            lines.decode_native_lines(b"private-malformed-marker", source=SOURCE)
        self.assertNotIn("private-malformed-marker", str(error.exception))

    def test_explicit_llvm_profile_retains_distinct_function_group_and_file_counts(self):
        raw = report(found=6, hit=4)
        with self.assertRaises(lines.NativeLinesError):
            lines.decode_native_lines(raw, source=SOURCE)
        result = lines.decode_llvm_file_lines(raw, source=SOURCE)
        description = result.describe()
        self.assertEqual(description["profile"], "llvm23-function-sum-and-file-lines-v1")
        self.assertEqual(description["function_group_line_coverage"], {"found": 6, "hit": 4, "basis_points": 6666})
        self.assertEqual(description["unique_file_line_coverage"], {"found": 4, "hit": 2, "basis_points": 5000})
        self.assertEqual(description["mapping_completeness"], "not-established")
        self.assertEqual(description["summary_reconciliation"], "not-established")
        self.assertEqual(description["measurement_status"], "data-only")
        self.assertEqual(description["uncovered_mapped_lines"], [2, 8])
        # Different main-file/expansion selection is not a proved inequality.
        reverse = lines.decode_llvm_file_lines(report(found=2, hit=1), source=SOURCE)
        self.assertEqual(len(reverse.rows), 4)
        self.assertEqual(reverse.summary.lines_found, 2)
        with self.assertRaises(dataclasses.FrozenInstanceError):
            result.rows = ()
        with self.assertRaises(TypeError):
            lines.decode_llvm_file_lines(raw, source=SOURCE, allow_mismatch=True)

    def test_explicit_llvm_profile_preserves_shared_format_source_order_and_budget_guards(self):
        raw = report(found=6, hit=4)
        for changed in (raw[:-1], raw+b"extra", raw.replace(b"DA:2,0", b"DA:2,00"),
                        raw.replace(b"DA:4,7", b"DA:2,7"), raw.replace(b"DA:2,0", b"DA:13,0"),
                        raw.replace(b"BRF:0", b"BRF:1"), raw.replace(b"DA:2,0", b"DA:2,18446744073709551616")):
            with self.subTest(changed=changed[:32]), self.assertRaises(lines.NativeLinesError):
                lines.decode_llvm_file_lines(changed, source=SOURCE)
        with self.assertRaises(lines.NativeLinesError):
            lines.decode_llvm_file_lines(raw, source=b"\0")
        over = report(tuple((n, 0) for n in range(1, 4098)))
        with self.assertRaisesRegex(lines.NativeLinesError, "^native line report row budget differs$"):
            lines.decode_llvm_file_lines(over, source=b"\n"*4097)

    def test_closed_entries_and_fresh_descriptions_have_no_authority_overrides(self):
        for decoder in (lines.decode_native_lines, lines.decode_llvm_file_lines):
            for key in ("backend", "source_path", "parser", "threshold", "max_rows", "max_bytes", "allow_mismatch", "receipt"):
                with self.subTest(decoder=decoder.__name__, key=key), self.assertRaises(TypeError):
                    decoder(report(), source=SOURCE, **{key: object()})
            result = decoder(report(), source=SOURCE)
            described = result.describe()
            described["source"]["sha256"] = "invented"
            described["uncovered_mapped_lines"].clear()
            described["eligibility"] = "invented"
            fresh = result.describe()
            self.assertEqual(fresh["source"]["sha256"], result.summary.source_sha256)
            self.assertEqual(fresh["uncovered_mapped_lines"], [2, 8])
            self.assertEqual(fresh["eligibility"], "not-evaluated")
            self.assertEqual(fresh["measurement_status"], "data-only")


if __name__ == "__main__":
    unittest.main()
