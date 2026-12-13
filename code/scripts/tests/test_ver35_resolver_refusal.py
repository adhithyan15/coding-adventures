"""Unique direct fixed-literal witnesses are stronger than code-only data."""

from __future__ import annotations

import dataclasses
import hashlib
import importlib.util
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_resolver_refusal as refusal
from test_ver35_fixture_refusal import abort
from test_ver35_rust_diagnostics import encode, record, span

CASES = (("use-type-error", "/input/use-fixture.rs", refusal.USE_ROOT, (382, 403)),
         ("module-type-error", "/input/module-fixture.rs", refusal.MODULE_ROOT, (499, 520)))


def good(context):
    _, file_name, _, region = context
    primary = span(*region)
    primary["file_name"] = file_name
    return record("E0308", primary=primary, message="mismatched types")


class ResolverRefusalTests(unittest.TestCase):
    def test_original_fixture_bytes_and_counted_regions_are_independent(self):
        import ver35_module_probe as modules
        import ver35_use_probe as uses

        self.assertEqual(refusal.USE_ROOT, uses.FIXTURES["type-error"])
        self.assertEqual(refusal.MODULE_ROOT, modules.FIXTURES["type-error"])
        self.assertEqual((len(refusal.USE_ROOT), len(refusal.MODULE_ROOT)), (405, 522))
        for _, _, source, (start, end) in CASES:
            self.assertEqual(source[start:end], b'"deliberate mismatch"')

    def test_both_contexts_reuse_frozen_data_without_an_authority_claim(self):
        for context in CASES:
            case, _, source, region = context
            raw = encode(good(context), abort())
            value = refusal.require_resolver_type_error(raw, case=case)
            self.assertEqual((value.start, value.end), region)
            result = value.describe()
            self.assertEqual(result["schema"], "ver35-fixed-resolver-refusal-data-v1")
            self.assertEqual(result["case"], case)
            self.assertEqual(result["sources"], [{"role": "root", "length": len(source), "sha256": hashlib.sha256(source).hexdigest()}])
            self.assertEqual(result["stderr"], {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()})
            for key, expected in (("scope", "fixed-refusal-data-only"), ("producer_origin", "not-authenticated"),
                                  ("source_binding", "not-established"), ("capability_verdict", "not-evaluated"), ("eligibility", "not-evaluated")):
                self.assertEqual(result[key], expected)
            with self.assertRaises(dataclasses.FrozenInstanceError):
                value.case = "other"
            with self.assertRaises(dataclasses.FrozenInstanceError):
                value.sources[0].length = 0
            result["sources"][0]["length"] = 0
            self.assertEqual(value.describe()["sources"][0]["length"], len(source))
            root = good(context)
            root["spans"][0]["byte_start"] += 1
            secondary = span()
            secondary["is_primary"] = False
            root["spans"].append(secondary)
            refusal.require_resolver_type_error(encode(root, record(None, level="warning")), case=case)

    def test_closed_context_precedes_decoder_and_policy_override_refuses(self):
        for case in (None, True, b"use-type-error", [], {}, "extern-json-type-error", "private-marker"):
            with patch.object(refusal, "decode_diagnostics", side_effect=AssertionError("no decode")), self.assertRaises(
                refusal.ResolverRefusalError
            ) as error:
                refusal.require_resolver_type_error(b"private-marker", case=case)
            self.assertNotIn("private-marker", str(error.exception))
        for key in ("source", "file_name", "code", "region", "backend"):
            with self.assertRaises(TypeError):
                refusal.require_resolver_type_error(encode(good(CASES[0])), case=CASES[0][0], **{key: None})

    def test_unique_root_abort_and_primary_count_are_stronger_than_old_code_checks(self):
        for context in CASES:
            root = good(context)
            for records in ((root, root), (root, abort(), abort()), (abort(),), (record("E0433"),),
                            (root, record("E0433")), (root, record(None, message="unrelated error")),
                            (record("E0308", level="warning", primary=root["spans"][0]),)):
                with self.subTest(case=context[0]), self.assertRaises(refusal.ResolverRefusalError):
                    refusal.require_resolver_type_error(encode(*records), case=context[0])
            for spans in ([], root["spans"]*2):
                value = good(context)
                value["spans"] = spans
                with self.assertRaises(refusal.ResolverRefusalError):
                    refusal.require_resolver_type_error(encode(value), case=context[0])

    def test_cross_case_direct_file_literal_and_expansion_are_required(self):
        for index, context in enumerate(CASES):
            case, _, source, region = context
            for key, value in (("file_name", CASES[1-index][1]), ("byte_start", 0), ("byte_end", len(source)),
                               ("byte_end", region[0]), ("is_primary", False),
                               ("expansion", {"span": span(), "macro_decl_name": "inert", "def_site_span": span()})):
                root = good(context)
                root["spans"][0][key] = value
                with self.subTest(case=case, key=key), self.assertRaises(refusal.ResolverRefusalError):
                    refusal.require_resolver_type_error(encode(root), case=case)
            with self.assertRaises(refusal.ResolverRefusalError):
                refusal.require_resolver_type_error(encode(good(CASES[1-index])), case=case)

    def test_children_rendered_messages_and_source_echoes_cannot_supply_witness(self):
        for context in CASES:
            root = record("E0433", message="source says error[E0308]")
            root["rendered"] = "error[E0308]: private-marker"
            child = good(context)
            del child["$message_type"]
            root["children"] = [child]
            with self.assertRaises(refusal.ResolverRefusalError):
                refusal.require_resolver_type_error(encode(root), case=context[0])
            root = good(context)
            root["spans"][0]["byte_start"] = 0
            root["spans"][0]["text"] = [{"text": "error[E0308]", "highlight_start": 1, "highlight_end": 2}]
            with self.assertRaises(refusal.ResolverRefusalError):
                refusal.require_resolver_type_error(encode(root), case=context[0])

    def test_pinned_schema_types_budgets_and_fixed_privacy(self):
        for context in CASES:
            for raw in (None, bytearray(encode(good(context))), b"", b"private-marker", encode(good(context))[:-1],
                        b"x"*(512*1024+1), encode(*(good(context) for _ in range(129)))):
                with self.assertRaises(refusal.ResolverRefusalError) as error:
                    refusal.require_resolver_type_error(raw, case=context[0])
                self.assertNotIn("private-marker", str(error.exception))
                self.assertNotIn("/input", str(error.exception))
            root = good(context)
            root["spans"][0]["is_primary"] = 1
            with self.assertRaises(refusal.ResolverRefusalError):
                refusal.require_resolver_type_error(encode(root), case=context[0])

    def test_pure_import_and_computation_acquire_no_host_backend(self):
        name = "ver35_resolver_refusal_pure_import"
        spec = importlib.util.spec_from_file_location(name, refusal.__file__)
        module = importlib.util.module_from_spec(spec)
        self.addCleanup(sys.modules.pop, name, None)
        sys.modules[name] = module
        raw = encode(good(CASES[0]))
        with patch("pathlib.Path.resolve", side_effect=AssertionError("no resolve")), patch(
            "os.open", side_effect=AssertionError("no file")
        ), patch("builtins.open", side_effect=AssertionError("no file")), patch("subprocess.Popen", side_effect=AssertionError("no process")):
            spec.loader.exec_module(module)
            self.assertEqual(module.require_resolver_type_error(raw, case=CASES[0][0]).describe()["eligibility"], "not-evaluated")


if __name__ == "__main__":
    unittest.main()
