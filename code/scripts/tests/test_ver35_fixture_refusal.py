"""Both closed contexts reject inert misleading error text and source swaps."""

from __future__ import annotations

import dataclasses
import hashlib
import importlib.util
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_fixture_refusal as refusal
from test_ver35_rust_diagnostics import encode, record, span

CASES = (
    ("source-map-json-type-error", "/input/source-fixture.rs", refusal.SOURCE_MAP_ROOT, (46, 67)),
    ("extern-json-type-error", "/input/extern-fixture.rs", refusal.EXTERN_ROOT, (66, 87)),
)


def good(context):
    _, file_name, _, region = context
    primary = span(*region)
    primary["file_name"] = file_name
    return record("E0308", primary=primary, message="mismatched types")


def abort():
    row = record(None, message="aborting due to 1 previous error")
    row["spans"] = []
    return row


class FixtureRefusalTests(unittest.TestCase):
    def test_fixed_context_bytes_and_regions_match_original_fixture_families(self):
        # These imports are test-side only: the pure receiver never acquires
        # native compiler staging or an ambient service by importing them.
        import ver35_extern_probe as extern
        import ver35_source_map_probe as source_map

        self.assertEqual(refusal.SOURCE_MAP_ROOT, source_map.FIXTURES["type-error"]["/input/source-fixture.rs"])
        self.assertEqual(refusal.SOURCE_MAP_MODULE, source_map.FIXTURES["type-error"]["/input/source_module.rs"])
        self.assertEqual(refusal.EXTERN_ROOT, extern.FIXTURES["type-error"])
        for _, _, source, (start, end) in CASES:
            self.assertEqual(source[start:end], b'"deliberate mismatch"')

    def test_both_contexts_return_frozen_identities_and_independent_descriptions(self):
        for context in CASES:
            case, _, source, region = context
            data = encode(good(context), abort())
            value = refusal.require_fixture_type_error(data, case=case)
            self.assertEqual((value.start, value.end), region)
            result = value.describe()
            self.assertEqual(result["case"], case)
            self.assertEqual(result["sources"][0], {"role": "root", "length": len(source), "sha256": hashlib.sha256(source).hexdigest()})
            self.assertEqual(result["stderr"], {"length": len(data), "sha256": hashlib.sha256(data).hexdigest()})
            self.assertEqual(result["scope"], "fixed-refusal-data-only")
            for key, expected in (("producer_origin", "not-authenticated"), ("source_binding", "not-established"),
                                  ("capability_verdict", "not-evaluated"), ("eligibility", "not-evaluated")):
                self.assertEqual(result[key], expected)
            self.assertEqual(len(value.sources), 2 if case == CASES[0][0] else 1)
            if len(value.sources) == 2:
                self.assertEqual(value.sources[1], refusal.SourceIdentity("module", len(refusal.SOURCE_MAP_MODULE),
                                                                        hashlib.sha256(refusal.SOURCE_MAP_MODULE).hexdigest()))
            with self.assertRaises(dataclasses.FrozenInstanceError):
                value.start = 0
            with self.assertRaises(dataclasses.FrozenInstanceError):
                value.sources[0].length = 0
            result["sources"][0]["length"] = 0
            self.assertEqual(value.describe()["sources"][0]["length"], len(source))
            row = good(context)
            row["spans"][0]["byte_start"] += 1
            secondary = span()
            secondary["is_primary"] = False
            row["spans"].append(secondary)  # non-primary secondary span remains data
            refusal.require_fixture_type_error(encode(row, record(None, level="warning")), case=case)

    def test_case_validation_precedes_decoder_and_rejects_policy_overrides(self):
        for case in (None, True, b"source-map-json-type-error", [], {}, "typed-mir-json-type-error", "private-marker"):
            with patch.object(refusal, "decode_diagnostics", side_effect=AssertionError("no decode")), self.assertRaises(
                refusal.FixtureRefusalError
            ) as error:
                refusal.require_fixture_type_error(b"private-marker", case=case)
            self.assertNotIn("private-marker", str(error.exception))
        for override in ("source", "file_name", "code", "region", "backend"):
            with self.assertRaises(TypeError):
                refusal.require_fixture_type_error(encode(good(CASES[0])), case=CASES[0][0], **{override: None})

    def test_exact_root_count_code_and_permitted_abort_summary(self):
        for context in CASES:
            root = good(context)
            for rows in ((root, root), (abort(),), (root, abort(), abort()), (record("E0433"),),
                         (root, record("E0433")), (root, record(None, message="unrelated error")),
                         (record("E0308", level="warning", primary=root["spans"][0]),)):
                with self.subTest(case=context[0]), self.assertRaises(refusal.FixtureRefusalError):
                    refusal.require_fixture_type_error(encode(*rows), case=context[0])

    def test_child_rendered_message_and_source_echo_cannot_supply_witness(self):
        for context in CASES:
            row = record("E0433", message="source mentions error[E0308]")
            row["rendered"] = "error[E0308]: private-marker"
            child = good(context)
            del child["$message_type"]
            row["children"] = [child]
            with self.assertRaises(refusal.FixtureRefusalError):
                refusal.require_fixture_type_error(encode(row), case=context[0])
            row = good(context)
            row["spans"][0]["byte_start"] = 0
            row["spans"][0]["text"] = [{"text": "error[E0308]", "highlight_start": 1, "highlight_end": 2}]
            with self.assertRaises(refusal.FixtureRefusalError):
                refusal.require_fixture_type_error(encode(row), case=context[0])

    def test_cross_case_file_region_expansion_and_primary_ambiguity_refuse(self):
        for index, context in enumerate(CASES):
            case, _, source, region = context
            for key, value in (("file_name", CASES[1-index][1]), ("byte_start", 0),
                               ("byte_end", len(source)), ("byte_end", region[0]), ("is_primary", False),
                               ("expansion", {"span": span(), "macro_decl_name": "inert", "def_site_span": span()})):
                row = good(context)
                row["spans"][0][key] = value
                with self.subTest(case=case, key=key), self.assertRaises(refusal.FixtureRefusalError):
                    refusal.require_fixture_type_error(encode(row), case=case)
            for spans in ([], good(context)["spans"] * 2, good(CASES[1-index])["spans"]):
                row = good(context)
                row["spans"] = spans
                with self.assertRaises(refusal.FixtureRefusalError):
                    refusal.require_fixture_type_error(encode(row), case=case)

    def test_pinned_schema_budgets_and_fixed_refusal_privacy(self):
        for context in CASES:
            for raw in (None, bytearray(encode(good(context))), b"", b"private-marker", encode(good(context))[:-1],
                        b"x"*(512*1024+1), encode(*(good(context) for _ in range(129)))):
                with self.assertRaises(refusal.FixtureRefusalError) as error:
                    refusal.require_fixture_type_error(raw, case=context[0])
                self.assertNotIn("private-marker", str(error.exception))
                self.assertNotIn("/input", str(error.exception))
            row = good(context)
            row["spans"][0]["is_primary"] = 1
            with self.assertRaises(refusal.FixtureRefusalError):
                refusal.require_fixture_type_error(encode(row), case=context[0])

    def test_pure_import_and_computation_need_no_host_backend(self):
        name = "ver35_fixture_refusal_pure_import"
        spec = importlib.util.spec_from_file_location(name, refusal.__file__)
        module = importlib.util.module_from_spec(spec)
        self.addCleanup(sys.modules.pop, name, None)
        sys.modules[name] = module
        payload = encode(good(CASES[0]))
        with patch("pathlib.Path.resolve", side_effect=AssertionError("no resolve")), patch(
            "os.open", side_effect=AssertionError("no file")
        ), patch("builtins.open", side_effect=AssertionError("no file")), patch("subprocess.Popen", side_effect=AssertionError("no process")):
            spec.loader.exec_module(module)
            self.assertEqual(module.require_fixture_type_error(payload, case=CASES[0][0]).describe()["eligibility"], "not-evaluated")


if __name__ == "__main__":
    unittest.main()
