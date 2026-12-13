"""Invented JSON/LCOV agreement retains its data-only, common-producer scope."""

from __future__ import annotations

import hashlib
import json
import sys
import unittest
from dataclasses import FrozenInstanceError
from decimal import Decimal, localcontext
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_bundled_coverage_data as old_fixture
import test_ver35_producer_sources as source_fixture
import ver35_bundled_coverage_data as lcov
import ver35_json_lcov_lines as data

MISSING = object()


def metric(count, covered, percent, *, complement=False):
    value = {"count": count, "covered": covered, "percent": percent}
    return value | {"notcovered": count-covered} if complement else value


def summary(lines, functions, instantiations, regions):
    return {"lines": metric(*lines), "functions": metric(*functions), "instantiations": metric(*instantiations),
            "regions": metric(*regions, complement=True), "branches": metric(0, 0, 0, complement=True),
            "mcdc": metric(0, 0, 0, complement=True)}


def fixture():
    main = {"filename": "/input/producer-src/main.rs", "branches": [], "expansions": [], "mcdc_records": [],
            "segments": [[1, 1, 0, True, True, False], [2, 1, 0, False, True, False],
                         [3, 1, 7, True, True, False], [3, 2, 0, False, False, False], [4, 1, 1, True, True, False]],
            "summary": summary((4, 3, 75), (2, 1, 50), (3, 1, 33.3333), (8, 4, 50))}
    statements = {"filename": "/input/producer-src/statements.rs", "branches": [], "expansions": [], "mcdc_records": [],
                  "segments": [[1, 1, 0, True, True, False]],
                  "summary": summary((1, 0, 0), (1, 0, 0), (1, 0, 0), (2, 0, 0))}
    return {"type": "llvm.coverage.json.export", "version": "3.1.0", "data": [{"files": [main, statements],
            "totals": summary((5, 3, 60), (3, 1, 33.3333), (4, 1, 25), (10, 4, 40))}]}


def encode(value):
    return json.dumps(value, indent=2, sort_keys=True).encode()


def report(main_rows=((1, 0), (3, 7), (4, 1))):
    return old_fixture.record("main.rs", rows=main_rows)+old_fixture.record("statements.rs", functions=1, functions_hit=0,
                                                                                 lines=1, lines_hit=0, rows=((1, 0),))


def source_arguments():
    value, members = source_fixture.fixture(dict(old_fixture.SOURCES))
    manifest = source_fixture.encode(value)
    return {"manifest": manifest, "source_members": members, "expected_sha256": hashlib.sha256(manifest).hexdigest()}


class JSONLCOVTests(unittest.TestCase):
    def check(self, value=None, *, payload=MISSING, detail=MISSING, arguments=None):
        return data.decode_json_lcov_lines(encode(fixture() if value is None else value) if payload is MISSING else payload,
                                           report() if detail is MISSING else detail, **(source_arguments() if arguments is None else arguments))

    def refuses(self, value=None, *, message=None, **kwargs):
        with self.assertRaises(data.JSONLCOVError) as error:
            self.check(value, **kwargs)
        if message:
            self.assertEqual(str(error.exception), message)
        for private in ("private_marker", "/input", "fn main", "18446744073709551615"):
            self.assertNotIn(private, str(error.exception))

    def test_original_documents_frozen_metrics_derived_views_and_different_units(self):
        raw, detail = encode(fixture()), report()
        result = self.check(payload=raw, detail=detail)
        self.assertIs(result.payload, raw)
        self.assertIs(result.lcov.report, detail)
        self.assertEqual(result.records[0].segments.rows, ((1, 0), (3, 7), (4, 1)))
        self.assertEqual(result.records[1].segments.rows, ((1, 0),))
        self.assertEqual(result.records[0].metrics[2].percent.as_tuple(), Decimal("33.3333").as_tuple())
        self.assertEqual(result.totals[3].notcovered, 6)
        described = result.describe()
        self.assertEqual(described["identity"], {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()})
        self.assertEqual(described["lcov_identity"]["sha256"], hashlib.sha256(detail).hexdigest())
        self.assertEqual(described["reported_function_group_line_coverage"]["found"], 5)
        self.assertEqual(described["unique_file_lines"]["found"], 4)
        view = described["segment_views"]["main.rs"]
        self.assertEqual(view["identity_scope"], "derived-segment-array")
        self.assertNotEqual(view["identity"], described["identity"])
        self.assertNotIn(result.records[0].segments.payload, raw)
        self.assertEqual(described["file_line_correspondence"], "exact-ordered-data-only")
        self.assertEqual(described["function_records"], "not-included")
        for key in ("mapping_completeness", "native_export_binding", "source_native_binding", "effect_closure"):
            self.assertEqual(described[key], "not-established")
        self.assertEqual(described["eligibility"], "not-evaluated")
        for owner, name in ((result, "payload"), (result.records[0], "name"), (result.totals[0], "count")):
            with self.assertRaises(FrozenInstanceError):
                setattr(owner, name, None)

    def test_reported_interior_percentages_stay_exact_without_rounding_claim(self):
        value = fixture()
        value["data"][0]["files"][0]["summary"]["instantiations"]["percent"] = 12.3456
        with localcontext() as context:
            context.prec, context.Emin, context.Emax = 1, -1, 1
            before = dict(context.flags)
            result = self.check(value)
            self.assertEqual(result.records[0].metrics[2].percent.as_tuple(), Decimal("12.3456").as_tuple())
            self.assertEqual(dict(context.flags), before)

    def test_root_header_version_cardinality_and_extra_sections_refuse(self):
        for root in ([], None, True, "private_marker"):
            self.refuses(payload=encode(root))
        for key, values in (("type", (None, True, "LLVM", 1)), ("version", (None, "2.0.1", "3.1", 3.1)),
                            ("data", (None, {}, [], [fixture()["data"][0]]*2))):
            for bad in values:
                value = fixture()
                value[key] = bad
                self.refuses(value)
        for target in ("root", "section", "file", "summary", "metric"):
            value = fixture()
            section = value["data"][0]
            owner = {"root": value, "section": section, "file": section["files"][0],
                     "summary": section["files"][0]["summary"], "metric": section["files"][0]["summary"]["lines"]}[target]
            owner["private_marker"] = []
            self.refuses(value, message="JSON LCOV object fields differ")
        value = fixture()
        value["data"][0]["functions"] = []
        self.refuses(value, message="JSON LCOV object fields differ")
        self.refuses(payload=b'{"private_marker":1,"private_marker":2}')
        self.refuses(payload=b"NaN")
        self.refuses(payload=b"\xff")

    def test_exact_file_roles_and_empty_unsupported_records(self):
        for bad in (None, {}, [], fixture()["data"][0]["files"][:1], fixture()["data"][0]["files"]*2):
            value = fixture()
            value["data"][0]["files"] = bad
            self.refuses(value)
        value = fixture()
        value["data"][0]["files"].reverse()
        self.refuses(value, message="JSON LCOV source role differs")
        for key in ("filename", "branches", "expansions", "mcdc_records", "segments", "summary"):
            value = fixture()
            del value["data"][0]["files"][0][key]
            self.refuses(value)
        for key in ("branches", "expansions", "mcdc_records"):
            for bad in (None, False, {}, [0], [{}]):
                value = fixture()
                value["data"][0]["files"][0][key] = bad
                self.refuses(value, message="JSON LCOV unsupported records present")
        for name in (None, 1, "/input/producer-src/foreign.rs", "/input/producer-src/statements.rs"):
            value = fixture()
            value["data"][0]["files"][0]["filename"] = name
            self.refuses(value, message="JSON LCOV source role differs")

    def test_metric_fields_true_integer_counts_and_complements(self):
        for key in ("count", "covered"):
            for bad in (None, True, "1", 1.0, -1, data.MAX_COUNT+1):
                value = fixture()
                value["data"][0]["files"][0]["summary"]["regions"][key] = bad
                self.refuses(value, message="JSON LCOV metric counts refused")
        value = fixture()
        value["data"][0]["files"][0]["summary"]["regions"]["covered"] = 9
        self.refuses(value, message="JSON LCOV metric counts refused")
        for bad in (None, True, "4", 4.0, -1, 3):
            value = fixture()
            value["data"][0]["files"][0]["summary"]["regions"]["notcovered"] = bad
            self.refuses(value, message="JSON LCOV metric complement differs")
        for category in ("branches", "mcdc"):
            value = fixture()
            value["data"][0]["files"][0]["summary"][category] = metric(1, 0, 0, complement=True)
            self.refuses(value, message="JSON LCOV unsupported coverage category")

    def test_percentage_ranges_types_and_endpoint_consistency(self):
        for bad in (None, True, "50", -0.1, 100.1):
            value = fixture()
            value["data"][0]["files"][0]["summary"]["regions"]["percent"] = bad
            self.refuses(value, message="JSON LCOV reported percentage refused")
        for percent in (0, 100):
            value = fixture()
            value["data"][0]["files"][0]["summary"]["regions"]["percent"] = percent
            self.refuses(value, message="JSON LCOV percentage endpoint differs")
        value = fixture()
        value["data"][0]["files"][1]["summary"]["lines"]["percent"] = 1
        self.refuses(value, message="JSON LCOV percentage endpoint differs")
        value = fixture()
        value["data"][0]["files"][0]["summary"]["regions"] = metric(8, 8, 100, complement=True)
        value["data"][0]["totals"]["regions"] = metric(10, 8, 80, complement=True)
        self.check(value)
        value["data"][0]["files"][0]["summary"]["regions"]["percent"] = 99
        self.refuses(value, message="JSON LCOV percentage endpoint differs")

    def test_independently_valid_summary_total_and_lcov_row_disagreements(self):
        value = fixture()
        value["data"][0]["files"][0]["summary"]["functions"] = metric(3, 1, 33)
        data._summary(data.decode_llvm_json(encode(value))["data"][0]["files"][0]["summary"])
        self.refuses(value, message="JSON LCOV function-group metrics disagree")
        value = fixture()
        value["data"][0]["totals"]["instantiations"] = metric(5, 1, 20)
        data._summary(data.decode_llvm_json(encode(value))["data"][0]["totals"])
        self.refuses(value, message="JSON LCOV aggregate metrics disagree")
        altered = report().replace(b"FNF:2", b"FNF:3", 1)
        lcov.decode_bundled_lines(altered, **source_arguments())
        self.refuses(detail=altered, message="JSON LCOV function-group metrics disagree")
        altered = report(((1, 0), (3, 8), (4, 1)))
        lcov.decode_bundled_lines(altered, **source_arguments())
        self.refuses(detail=altered, message="JSON LCOV ordered mapped rows disagree")
        value = fixture()
        value["data"][0]["files"][0]["segments"][2][2] = 8
        data.segment_data.decode_segment_lines(json.dumps(value["data"][0]["files"][0]["segments"]).encode())
        self.refuses(value, message="JSON LCOV ordered mapped rows disagree")

    def test_segment_type_saturation_order_span_and_source_guards(self):
        for segments in (None, {}, [None], [[]], [[1, 1, 0, True, True]], [[1, 1, 0, True, True, False, 0]]):
            value = fixture()
            value["data"][0]["files"][0]["segments"] = segments
            self.refuses(value)
        for index, bad in ((0, True), (1, 1.0), (2, "7"), (3, 1), (4, None), (5, [])):
            value = fixture()
            value["data"][0]["files"][0]["segments"][0][index] = bad
            with patch.object(data.segment_data, "decode_segment_lines", side_effect=AssertionError("types first")):
                self.refuses(value, message="JSON LCOV segment field types differ")
        value = fixture()
        value["data"][0]["files"][0]["segments"].append([5, 1, 0, False, True, False])
        with patch.object(data.segment_data, "decode_segment_lines", side_effect=AssertionError("source first")):
            self.refuses(payload=encode(value), message="JSON LCOV segment line exceeds source")
        for edit in ("saturation", "column", "order"):
            value = fixture()
            segments = value["data"][0]["files"][0]["segments"]
            if edit == "saturation":
                segments[2][2] = 2**63-1
            elif edit == "column":
                segments[0][1] = 0
            else:
                segments[0], segments[1] = segments[1], segments[0]
            self.refuses(value, message="JSON LCOV segment data refused")

    def test_actual_source_bound_scan_span_and_one_over(self):
        members = dict(old_fixture.SOURCES) | {"main.rs": b"m\n"*4097}
        manifest_value, members = source_fixture.fixture(members)
        manifest = source_fixture.encode(manifest_value)
        arguments = {"manifest": manifest, "source_members": members, "expected_sha256": hashlib.sha256(manifest).hexdigest()}
        detail = old_fixture.record("main.rs", lines=4096, lines_hit=4096, rows=tuple((line, 3) for line in range(1, 4097)))
        detail += old_fixture.record("statements.rs", functions=1, functions_hit=0, lines=1, lines_hit=0, rows=((1, 0),))
        value = fixture()
        value["data"][0]["files"][0]["segments"] = [[1, 1, 3, True, True, False], [4096, 1, 2, True, True, False]]
        value["data"][0]["files"][0]["summary"]["lines"] = metric(4096, 4096, 100)
        value["data"][0]["totals"]["lines"] = metric(4097, 4096, 99.9)
        self.assertEqual(len(self.check(value, detail=detail, arguments=arguments).records[0].segments.rows), 4096)
        value["data"][0]["files"][0]["segments"][-1][0] = 4097
        self.refuses(value, detail=detail, arguments=arguments, message="JSON LCOV segment data refused")

    def test_actual_aggregate_segment_bound_and_one_over_before_view(self):
        value = fixture()
        segments = [[1, column, 3, True, True, False] for column in range(1, 8192)]
        value["data"][0]["files"][0]["segments"] = segments
        compact = json.dumps(value, separators=(",", ":")).encode()
        self.assertLess(len(compact), data.MAX_BYTES)
        self.check(payload=compact, detail=report(((1, 3),)))
        segments.append([1, 8192, 3, True, True, False])
        raw = json.dumps(value, separators=(",", ":")).encode()
        self.assertLess(len(raw), data.MAX_BYTES)
        with patch.object(data, "_segments", side_effect=AssertionError("aggregate first")):
            self.refuses(payload=raw, detail=report(((1, 3),)), message="JSON LCOV aggregate segments exceed bounds")

    def test_real_json_byte_boundary_and_independent_lcov_byte_limit(self):
        raw = encode(fixture())
        raw += b" "*(data.MAX_BYTES-len(raw))
        self.check(payload=raw)
        with patch.object(data.lcov_data, "decode_bundled_lines", side_effect=AssertionError("byte bound first")):
            for bad in (raw+b" ", b"", None, True, "{}", bytearray(raw), memoryview(raw)):
                self.refuses(payload=bad)
        with patch.object(data, "decode_llvm_json", side_effect=AssertionError("LCOV first")):
            self.refuses(detail=b"x"*(lcov.MAX_DETAIL+1), message="JSON LCOV source or LCOV data refused")
        for key in ("backend", "max_bytes", "parser", "command", "source"):
            with self.assertRaises(TypeError):
                data.decode_json_lcov_lines(encode(fixture()), report(), **source_arguments(), **{key: object()})

    def test_original_source_bundle_precedes_json_and_changed_valid_source_is_data(self):
        arguments = source_arguments()
        for changed in (arguments | {"expected_sha256": "0"*64}, arguments | {"manifest": b"private_marker"},
                        arguments | {"source_members": arguments["source_members"] | {"main.rs": b"private_marker"}}):
            with patch.object(data, "decode_llvm_json", side_effect=AssertionError("source first")):
                self.refuses(arguments=changed, message="JSON LCOV source or LCOV data refused")
        members = dict(old_fixture.SOURCES) | {"main.rs": b"fn other() {}\n// two\n// three\n// four\n"}
        value, members = source_fixture.fixture(members)
        manifest = source_fixture.encode(value)
        changed = {"manifest": manifest, "source_members": members, "expected_sha256": hashlib.sha256(manifest).hexdigest()}
        result = self.check(arguments=changed)
        self.assertEqual(result.lcov.records[0].source, members["main.rs"])
        self.assertEqual(result.describe()["source_native_binding"], "not-established")

    def test_actual_uint32_summary_boundary_and_old_full_uint64_lcov(self):
        value = fixture()
        files = value["data"][0]["files"]
        files[0]["summary"]["regions"] = metric(data.MAX_COUNT-2, data.MAX_COUNT-3, 99.9, complement=True)
        files[1]["summary"]["regions"] = metric(2, 1, 50, complement=True)
        value["data"][0]["totals"]["regions"] = metric(data.MAX_COUNT, data.MAX_COUNT-2, 99.9, complement=True)
        self.assertEqual(self.check(value).totals[3].count, data.MAX_COUNT)
        value["data"][0]["totals"]["regions"]["count"] += 1
        self.refuses(value, message="JSON LCOV metric counts refused")
        original = report(((1, 0), (3, 2**64-1), (4, 1)))
        self.assertEqual(lcov.decode_bundled_lines(original, **source_arguments()).records[0].rows[1][1], 2**64-1)


if __name__ == "__main__":
    unittest.main()
