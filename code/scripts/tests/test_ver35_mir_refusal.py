"""Inert diagnostic text cannot replace the fixed root/span witness."""

from __future__ import annotations

import copy
import dataclasses
import importlib.util
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_mir_refusal as refusal
from test_ver35_rust_diagnostics import encode, record, span


def good():
    primary = span(*refusal.REGION)
    primary["file_name"] = refusal.FILE
    return record("E0308", primary=primary, message="mismatched types")


def abort():
    value = record(None, message="aborting due to 1 previous error")
    value["spans"] = []
    return value


class MirRefusalTests(unittest.TestCase):
    def test_exact_fixed_root_and_direct_literal_span_are_only_frozen_data(self):
        value = refusal.require_mir_type_error(encode(good(), abort()))
        self.assertEqual((value.start, value.end), refusal.REGION)
        description = value.describe()
        self.assertEqual(description["code"], "E0308")
        self.assertEqual(description["scope"], "fixed-refusal-data-only")
        self.assertEqual(description["producer_origin"], "not-authenticated")
        self.assertEqual(description["source_binding"], "not-established")
        self.assertEqual(description["eligibility"], "not-evaluated")
        with self.assertRaises(dataclasses.FrozenInstanceError):
            value.start = 0
        # A direct nonempty subspan of the fixed literal is still in-region.
        row = good()
        row["spans"][0]["byte_start"] += 1
        refusal.require_mir_type_error(encode(row))

    def test_root_count_code_and_allowed_abort_summary_are_independent(self):
        for rows in ((record("E0433"),), (good(), good()), (abort(),), (good(), abort(), abort()),
                     (good(), record("E0433")), (good(), record(None, message="unrelated error")),
                     (record("E0308", level="warning", primary=good()["spans"][0]),)):
            with self.subTest(rows=len(rows)), self.assertRaises(refusal.MirRefusalError):
                refusal.require_mir_type_error(encode(*rows))
        warning = record(None, level="warning", message="non-proving warning")
        refusal.require_mir_type_error(encode(good(), warning, abort()))

    def test_rendered_message_child_and_source_echo_cannot_supply_root_code(self):
        misleading = record("E0433", message="source mentions error[E0308]")
        misleading["rendered"] = "error[E0308]: misleading rendered text"
        child = good()
        del child["$message_type"]
        misleading["children"] = [child]
        with self.assertRaises(refusal.MirRefusalError):
            refusal.require_mir_type_error(encode(misleading))
        wrong_span = good()
        wrong_span["spans"][0]["byte_start"] = 0
        wrong_span["spans"][0]["text"] = [{"text": "error[E0308]", "highlight_start": 1, "highlight_end": 2}]
        with self.assertRaises(refusal.MirRefusalError):
            refusal.require_mir_type_error(encode(wrong_span))

    def test_primary_count_file_region_and_expansion_are_closed(self):
        values = []
        for key, value in (("file_name", "/input/other.rs"), ("byte_start", 0),
                           ("byte_end", len(refusal.SOURCE)), ("byte_end", refusal.REGION[0]), ("is_primary", False)):
            row = good()
            row["spans"][0][key] = value
            values.append(row)
        no_primary = good()
        no_primary["spans"] = []
        extra_primary = good()
        extra_primary["spans"] *= 2
        expanded = good()
        expanded["spans"][0]["expansion"] = {"span": span(), "macro_decl_name": "inert", "def_site_span": span()}
        values += [no_primary, extra_primary, expanded]
        for row in values:
            with self.subTest(row=row["code"]), self.assertRaises(refusal.MirRefusalError):
                refusal.require_mir_type_error(encode(row))

    def test_schema_types_budgets_override_and_refusal_privacy(self):
        for raw in (None, bytearray(encode(good())), b"", b"private-malformed-marker", encode(good())[:-1],
                    b"x"*(512*1024+1), encode(*(good() for _ in range(129)))):
            with self.subTest(raw=type(raw)), self.assertRaises(refusal.MirRefusalError) as error:
                refusal.require_mir_type_error(raw)
            self.assertNotIn("private-malformed-marker", str(error.exception))
            self.assertNotIn("/input", str(error.exception))
        row = good()
        row["spans"][0]["is_primary"] = 1
        with self.assertRaises(refusal.MirRefusalError):
            refusal.require_mir_type_error(encode(row))
        with self.assertRaises(TypeError):
            refusal.require_mir_type_error(encode(good()), source_override=b"other")

    def test_pure_import_and_computation_acquire_no_host_backend(self):
        name = "ver35_mir_refusal_pure_import"
        spec = importlib.util.spec_from_file_location(name, refusal.__file__)
        module = importlib.util.module_from_spec(spec)
        self.addCleanup(sys.modules.pop, name, None)
        sys.modules[name] = module
        data = encode(copy.deepcopy(good()))
        with patch("pathlib.Path.resolve", side_effect=AssertionError("no host resolve")), patch(
            "os.open", side_effect=AssertionError("no file")
        ), patch("builtins.open", side_effect=AssertionError("no file")), patch("subprocess.Popen", side_effect=AssertionError("no process")):
            spec.loader.exec_module(module)
            self.assertEqual(module.require_mir_type_error(data).describe()["eligibility"], "not-evaluated")


if __name__ == "__main__":
    unittest.main()
