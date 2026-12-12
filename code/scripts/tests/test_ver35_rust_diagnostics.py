"""Inert JSON controls: diagnostic prose never proves compiler refusal."""

import copy
import dataclasses
import json
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_rust_diagnostics as diagnostics

FILE = "/input/codec/src/lib.rs"
SOURCE = b"// original\nunsafe {}\n"
REGIONS = ((12, len(SOURCE)),)


def span(start=12, end=21):
    return {"file_name": FILE, "byte_start": start, "byte_end": end,
            "line_start": 2, "line_end": 2, "column_start": 1, "column_end": 10,
            "is_primary": True, "text": [{"text": "unsafe {}", "highlight_start": 1, "highlight_end": 10}],
            "label": None, "suggested_replacement": None, "suggestion_applicability": None, "expansion": None}


def record(code="unsafe_code", level="error", primary=None, message="use of an unsafe block"):
    return {"$message_type": "diagnostic", "message": message,
            "code": None if code is None else {"code": code, "explanation": None},
            "level": level, "spans": [span() if primary is None else primary], "children": [],
            "rendered": "non-proving rendered message"}


def encode(*records):
    return ("\n".join(json.dumps(value, separators=(",", ":")) for value in records) + "\n").encode()


class RustDiagnosticsTests(unittest.TestCase):
    def check(self, *records, case="unsafe", source=SOURCE, regions=REGIONS):
        return diagnostics.require_probe_refusal(encode(*(records or (record(),))), case=case,
                                                  source=source, regions=regions)

    def refuses(self, *records, **kwargs):
        with self.assertRaises(diagnostics.DiagnosticError) as error:
            self.check(*records, **kwargs)
        self.assertNotIn("/input", str(error.exception))

    def test_actual_code_and_direct_probe_span_give_only_frozen_data(self):
        result = self.check()
        self.assertEqual((result.case, result.code, result.start, result.end), ("unsafe", "unsafe_code", 12, 21))
        summary = result.describe()
        self.assertEqual(summary["producer_origin"], "not-authenticated")
        self.assertEqual(summary["eligibility"], "not-evaluated")
        self.assertNotIn("unsafe {}", str(summary))
        with self.assertRaises(dataclasses.FrozenInstanceError):
            result.code = "E0433"
        decoded = diagnostics.decode_diagnostics(encode(record()))
        self.assertEqual(decoded[0].spans[0].start, 12)

    def test_prose_children_notes_and_warnings_cannot_supply_refusal_identity(self):
        for code, level in (("E0080", "error"), (None, "error"), ("unsafe_code", "warning"),
                            ("unsafe_code", "note"), ("unsafe_code", "help")):
            self.refuses(record(code, level, message="E0453 unsafe_code E0433 forbid(unsafe_code)"))
        value = record("E0080")
        child = record()
        del child["$message_type"]
        value["children"] = [child]
        self.refuses(value)
        self.refuses(record(), record("E0080"))
        self.refuses(record(), record(None))
        summary = record(None, message="aborting due to 2 previous errors; 1 warning emitted")
        summary["spans"] = []
        self.check(record(), summary, record(None, "failure-note"))
        for message in ("aborting due to 0 previous errors", "aborting due to 1 previous error injected"):
            self.refuses(record(), summary | {"message": message})

    def test_four_closed_code_policies(self):
        for case, code in (("ambient-std", "E0433"), ("missing-module", "E0433"),
                           ("unsafe", "unsafe_code"), ("allow-override", "E0453")):
            self.check(record(code), case=case)
            self.refuses(record("E0308"), case=case)
        self.check(record("E0453"), record(), case="allow-override")
        self.refuses(record(), case="allow-override")
        for case in (None, True, [], "other"):
            self.refuses(case=case)

    def test_probe_match_requires_direct_primary_original_utf8_byte_range(self):
        expansion = {"span": span(), "macro_decl_name": "m!", "def_site_span": span()}
        for change in ({"is_primary": False}, {"byte_start": 0, "byte_end": 4},
                       {"byte_start": 12, "byte_end": 12}, {"byte_end": len(SOURCE) + 1},
                       {"file_name": "/other"}, {"expansion": expansion}):
            self.refuses(record(primary=span() | change))
        value = record(primary=span() | {"is_primary": False})
        value["spans"].append(span() | {"is_primary": False})
        self.refuses(value)
        raw = "\ufeff// λ\r\nunsafe {}\r\n".encode()
        start = raw.index(b"unsafe")
        self.check(record(primary=span(start, start + 9)), source=raw, regions=((start, len(raw)),))
        self.refuses(record(primary=span(1, 2)), source=raw, regions=((1, 2),))
        self.check(regions=((0, 4), REGIONS[0]))

    def test_sources_and_regions_are_exact_bounded_immutable_inputs(self):
        for source in (None, "text", bytearray(SOURCE), b"\xff"):
            self.refuses(source=source)
        for regions in (None, [], (), ((True, 21),), ((12, False),), ((-1, 21),), ((12, 12),),
                        ((12, 999),), ((12, 21), (0, 5)), ((0, 15), (12, 21)), ([12, 21],),
                        ((1, 2, 3),), ((1, 2),) * 9):
            self.refuses(regions=regions)
        with patch.object(diagnostics, "MAX_SOURCE", 1):
            self.refuses()

    def test_exact_pinned_schema_and_types(self):
        mutations = {"$message_type": [None, "other"], "message": [None, 1, "\ud800"],
                     "code": [False, {}, {"code": "E0433"}, {"code": "E0433", "explanation": 1},
                              {"code": "NO", "explanation": None}], "level": [None, "fatal"],
                     "spans": [None, {}, [None]], "children": [None, {}, [None]], "rendered": [1, "\ud800"]}
        for field, replacements in mutations.items():
            for replacement in replacements:
                self.refuses(record() | {field: replacement})
        for key in record():
            value = record()
            del value[key]
            self.refuses(value)
        self.refuses(record() | {"approved": True})
        for field, replacements in {"file_name": [1, "\ud800"], "byte_start": [True, -1, 2**64],
                                    "byte_end": [0], "line_start": [False], "column_end": [-1],
                                    "is_primary": [1], "text": [None, [None], [{}]],
                                    "label": [1], "suggested_replacement": [False],
                                    "suggestion_applicability": [1], "expansion": [{}]}.items():
            for replacement in replacements:
                self.refuses(record(primary=span() | {field: replacement}))

    def test_ndjson_structure_and_total_budgets(self):
        payload = encode(record())
        for invalid in (None, "text", bytearray(payload), b"", b"\xff\n", payload[:-1], payload + b"\n",
                        b"\r\n", b'{"a":1,"a":2}\n', b"[" * 17 + b"0" + b"]" * 17 + b"\n",
                        payload.replace(b'"byte_start":12', b'"byte_start":1.0'),
                        payload.replace(b'"byte_start":12', b'"byte_start":NaN'),
                        payload.replace(b'"byte_start":12', b'"byte_start":' + b"9" * 4301)):
            with self.assertRaises(diagnostics.DiagnosticError):
                diagnostics.decode_diagnostics(invalid)
        for name, maximum in (("MAX_BYTES", 1), ("MAX_LINES", 1), ("MAX_DIAGNOSTICS", 1), ("MAX_SPANS", 1)):
            with patch.object(diagnostics, name, maximum), self.assertRaises(diagnostics.DiagnosticError):
                diagnostics.decode_diagnostics(encode(record(), record()))
        child = record()
        del child["$message_type"]
        self.refuses(record() | {"children": [child] * 129})
        with patch.object(diagnostics, "MAX_DIAGNOSTICS", 1):
            self.refuses(record() | {"children": [child]})

    def test_nested_shapes_rendering_and_budgets_do_not_create_proof(self):
        value = record()
        value["code"]["explanation"] = "documentation only"
        value["rendered"] = None
        value["spans"][0].update(label="label", suggested_replacement="replacement",
                                  suggestion_applicability="MaybeIncorrect")
        self.check(record(None, "warning"), value)
        self.refuses(record(primary=span() | {"text": [span()["text"][0] | {"highlight_end": 0}]}))
        self.refuses(record(primary=span() | {"text": [None] * 513}))
        with patch.object(diagnostics, "MAX_SPANS", 1):
            self.refuses(record() | {"spans": [span(), span()]})
        child = record()
        del child["$message_type"]
        with patch.object(diagnostics, "MAX_CHILD_DEPTH", 0):
            self.refuses(record() | {"children": [child]})
            self.refuses(record(primary=span() | {"expansion": {
                "span": span(), "macro_decl_name": "m!", "def_site_span": span()}}))
        # Global packet size dominates this helper's default string ceiling.
        # Exercise its own refusal independently, without a large allocation.
        with patch.object(diagnostics, "MAX_BYTES", 1), self.assertRaises(diagnostics.DiagnosticError):
            diagnostics._text("xx")
        for coordinate in ("byte_start", "byte_end"):
            raw = "\ufeffunsafe {}".encode()
            bounds = (1, 12) if coordinate == "byte_start" else (0, 2)
            self.refuses(record(primary=span(*bounds)), source=raw, regions=((0, len(raw)),))
        # Children remain non-proving even beside an otherwise allowed error.
        value = record("E0433", primary=span() | {"is_primary": False})
        value["children"] = [copy.deepcopy(child) | {"code": {"code": "E0433", "explanation": None}}]
        self.refuses(value, case="ambient-std")


if __name__ == "__main__":
    unittest.main()
