"""Integer coverage summaries are data, never a production coverage receipt."""

import dataclasses
import hashlib
import importlib.util
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_native_coverage_summary as coverage

SOURCE = b"// private-source-code\nfn first() {}\nfn second() {}\n// last\n// end\n"


def summary(*, functions=3, functions_hit=2, lines=5, lines_hit=3, branches=0, branches_hit=0):
    return (f"SF:/input/definition-driver.rs\nFNF:{functions}\nFNH:{functions_hit}\n"
            f"BRF:{branches}\nBRH:{branches_hit}\nLF:{lines}\nLH:{lines_hit}\nend_of_record\n").encode()


class NativeCoverageSummaryTests(unittest.TestCase):
    def check(self, payload=None, source=SOURCE):
        return coverage.decode_native_coverage(summary() if payload is None else payload, source=source)

    def refuses(self, payload=None, source=SOURCE):
        with self.assertRaises(coverage.CoverageSummaryError) as error:
            self.check(payload, source)
        self.assertNotIn("private-source-code", str(error.exception))
        self.assertNotIn("/input", str(error.exception))

    def test_reported_integer_arithmetic_and_frozen_data_remain_unqualified(self):
        result = self.check()
        report = result.describe()
        self.assertEqual(result.summary, summary())
        self.assertEqual(report["reported_function_basis_points"], 6666)
        self.assertEqual(report["reported_line_basis_points"], 6000)
        self.assertEqual(report["source"]["sha256"], hashlib.sha256(SOURCE).hexdigest())
        self.assertEqual(report["measurement_status"], "data-only")
        self.assertEqual(report["measurement_origin"], "not-authenticated")
        self.assertEqual(report["production_artifact_coverage"], "not-established")
        self.assertEqual(report["branch_coverage"], "unmeasured")
        self.assertEqual(report["region_coverage"], "unmeasured")
        self.assertEqual(report["eligibility"], "not-evaluated")
        self.assertNotIn("private-source-code", str(report))
        with self.assertRaises(dataclasses.FrozenInstanceError):
            result.functions_hit = 3
        self.assertEqual(self.check(summary(functions_hit=0, lines_hit=0)).describe()["reported_line_basis_points"], 0)
        fabricated = self.check(summary(functions=1, functions_hit=1, lines=1, lines_hit=1), b"arbitrary source")
        self.assertEqual(fabricated.describe()["reported_line_basis_points"], 10000)
        self.assertEqual(fabricated.describe()["semantic_completeness"], "not-established")
        self.assertEqual(fabricated.describe()["instrumented_artifact_binding"], "not-established")
        with self.assertRaises(TypeError):
            coverage.decode_native_coverage(summary(), source=SOURCE, threshold=0)

    def test_raw_unicode_bom_crlf_and_unterminated_source_identities_are_preserved(self):
        original = "// λ\nfn first() {}".encode()
        altered = b"\xef\xbb\xbf" + original.replace(b"\n", b"\r\n")
        a = self.check(summary(lines=2, lines_hit=2), original).describe()
        b = self.check(summary(lines=2, lines_hit=2), altered).describe()
        self.assertEqual(a["source"]["physical_lines"], 2)
        self.assertEqual(b["source"]["physical_lines"], 2)
        self.assertNotEqual(a["source"]["sha256"], b["source"]["sha256"])
        self.assertEqual(b["source"]["length"], len(altered))
        self.refuses(summary(lines=3, lines_hit=1), original)

    def test_exact_framing_single_source_record_tag_order_and_private_refusals(self):
        payload = summary()
        records = payload.splitlines(keepends=True)
        swapped = records.copy()
        swapped[1], swapped[2] = swapped[2], swapped[1]
        for bad in (b"", b"\xff", payload[:-1], payload+b"\n", payload*2, payload.replace(b"\n", b"\r\n"),
                    b"\n"+payload, payload.replace(b"SF:/input/definition-driver.rs", b"SF:/private/source.rs"),
                    payload.replace(b"end_of_record", b"end_of_record "), b"".join(swapped),
                    b"".join(records[:1]+records[2:]), payload.replace(b"FNF:3", b"FNH:3"),
                    payload.replace(b"FNF:3", b"FNF:3\nFNDA:3,private-source-code"),
                    payload.replace(b"FNF:3", b"FNF:3:extra"), b"x"*1024, b"x"*1025):
            with self.subTest(length=len(bad)):
                self.refuses(bad)

    def test_canonical_unsigned_bounded_counts_and_zero_denominators(self):
        for bad in ("00", "03", "+3", "-1", " 3", "3 ", "3.0", "3e0", "NaN", "Infinity", "true",
                    "4294967296", "99999999999", "", "private-source-code"):
            self.refuses(summary(functions=bad))
        for args in ({"functions": 0, "functions_hit": 0}, {"functions": 65537}, {"functions": 4294967295},
                     {"functions_hit": 4}, {"lines": 0, "lines_hit": 0}, {"lines": 6}, {"lines_hit": 6},
                     {"branches": 1}, {"branches_hit": 1}, {"branches": 1, "branches_hit": 1}):
            self.refuses(summary(**args))
        self.assertEqual(self.check(summary(functions=65536, functions_hit=65536)).describe()["reported_function_basis_points"], 10000)

    def test_exact_input_types_source_utf8_nul_and_physical_byte_ceiling(self):
        class Bytes(bytes):
            pass
        for bad in (None, "text", bytearray(summary()), memoryview(summary()), Bytes(summary())):
            with self.assertRaises(coverage.CoverageSummaryError):
                coverage.decode_native_coverage(bad, source=SOURCE)
        for bad in (None, "text", bytearray(SOURCE), Bytes(SOURCE), b"", b"\xff", b"a\0b", b"x"*65537):
            self.refuses(source=bad)
        source = b"\n"*65536
        self.assertEqual(self.check(summary(lines=65536, lines_hit=1), source).describe()["source"]["physical_lines"], 65536)

    def test_pure_import_and_computation_acquire_no_host_service(self):
        name = "ver35_native_coverage_pure_test"
        spec = importlib.util.spec_from_file_location(name, coverage.__file__)
        module = importlib.util.module_from_spec(spec)
        sys.modules[name] = module
        self.addCleanup(sys.modules.pop, name, None)
        with patch("pathlib.Path.resolve", side_effect=AssertionError("no resolve")), patch("os.open", side_effect=AssertionError("no file")), patch(
            "builtins.open", side_effect=AssertionError("no file")
        ), patch("subprocess.Popen", side_effect=AssertionError("no process")):
            spec.loader.exec_module(module)
            self.assertEqual(module.decode_native_coverage(summary(), source=SOURCE).describe()["scope"], "producer-source-only")


if __name__ == "__main__":
    unittest.main()
