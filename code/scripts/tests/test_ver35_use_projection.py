"""Namespace identities and explicit unknowns remain data, never effects proof."""

import copy
import dataclasses
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_extern_projection as data
import ver35_use_projection as uses


def resolution(kind="absent", crate=None, definition=None, target_kind=None):
    return {"kind": kind, "crate": crate, "definition": definition, "target_kind": target_kind}


def fixture(profile="fixed-fixture", kind="single"):
    nested = data.fixture(profile)
    return uses.CONTEXT | {"profile": profile, "crate_name": nested["crate_name"], "extern_projection": nested,
        "uses": [{"definition": 5, "kind": kind, "alias": "benign" if kind == "single" else None,
                  "namespaces": {"type": resolution("external", 1, 123, "module"),
                                 "value": resolution("local", 0, 6, "function"), "macro": resolution("unknown")}}]}


class UseProjectionTests(unittest.TestCase):
    def check(self, value=None, profile="fixed-fixture"):
        return uses.decode_use_projection(data.encode(fixture(profile) if value is None else value), profile=profile)

    def refuses(self, value=None, **kwargs):
        with self.assertRaises(uses.UseProjectionError) as error:
            self.check(value, **kwargs)
        self.assertNotIn("benign", str(error.exception))

    def test_both_closed_contexts_keep_namespaces_aliases_and_frozen_metadata_distinct(self):
        for profile in ("fixed-fixture", "core-alloc-v1"):
            value = fixture(profile)
            before = copy.deepcopy(value)
            result = self.check(value, profile)
            self.assertEqual(value, before)
            self.assertEqual(result.uses[0].alias, "benign")
            self.assertEqual(result.uses[0].namespaces[0].kind, "external")
            self.assertEqual(result.uses[0].namespaces[1].definition, 6)
            summary = result.describe()
            self.assertEqual(summary["external_namespace_count"], 1)
            self.assertEqual(summary["local_namespace_count"], 1)
            self.assertEqual(summary["unknown_namespace_count"], 1)
            self.assertEqual(summary["producer_origin"], "not-authenticated")
            self.assertEqual(summary["capability_verdict"], "not-evaluated")
            self.assertNotIn("benign", str(summary))
            with self.assertRaises(dataclasses.FrozenInstanceError):
                result.uses[0].alias = "std"
            with self.assertRaises(dataclasses.FrozenInstanceError):
                result.uses[0].namespaces[0].crate = 2
        value["uses"][0]["alias"] = "std"
        self.assertEqual(self.check(value, "core-alloc-v1").uses[0].namespaces[0].crate, 1)

    def test_glob_nested_and_unknown_gaps_never_become_namespace_or_effect_closure(self):
        for kind in ("glob", "nested"):
            result = self.check(fixture(kind=kind)).describe()
            self.assertEqual(result[kind + "_use_count"], 1)
            self.assertEqual(result["glob_members"], "not-expanded")
            self.assertEqual(result["use_tree_edges"], "not-projected")
        value = fixture(kind="nested")
        value["uses"][0]["namespaces"] = {key: resolution() for key in uses.NAMESPACES}
        self.check(value)
        for kind in ("single", "glob"):
            changed = copy.deepcopy(value)
            changed["uses"][0].update(kind=kind, alias="_" if kind == "single" else None)
            self.refuses(changed)
        value = fixture()
        value["uses"][0]["namespaces"]["macro"] = resolution()
        self.assertEqual(self.check(value).describe()["unknown_namespace_count"], 0)
        self.assertEqual(self.check(value).describe()["eligibility"], "not-evaluated")

    def test_complete_sorted_use_definition_coverage_and_empty_invented_data(self):
        value = fixture()
        for rows in (None, {}, [], [None], value["uses"] * 2, value["uses"] * 1025):
            self.refuses(value | {"uses": rows})
        for definition in (True, -1, 0, 6, 999):
            changed = copy.deepcopy(value)
            changed["uses"][0]["definition"] = definition
            self.refuses(changed)
        value["extern_projection"]["inventory"]["definitions"].append(
            {"index": 7, "kind": "use", "parent": 0, "payload": {}})
        value["uses"].append(copy.deepcopy(value["uses"][0]) | {"definition": 7})
        self.check(value)
        self.refuses(value | {"uses": value["uses"][::-1]})
        value = fixture()
        value["extern_projection"]["inventory"]["definitions"] = value["extern_projection"]["inventory"]["definitions"][:1]
        value["extern_projection"].update(bindings=[], external_crates=[])
        value["uses"] = []
        summary = self.check(value).describe()
        self.assertEqual(summary["use_count"], 0)
        self.assertEqual(summary["semantic_completeness"], "not-established")

    def test_namespace_types_crate_and_local_kind_identity_are_independently_checked(self):
        for change in ({"kind": []}, {"kind": "future"}, {"crate": True}, {"crate": 0}, {"crate": 999},
                       {"definition": False}, {"definition": -1}, {"definition": 2**32},
                       {"target_kind": None}, {"target_kind": "future"}, {"extra": True}):
            value = fixture()
            value["uses"][0]["namespaces"]["type"].update(change)
            self.refuses(value)
        for change in ({"crate": 1}, {"definition": 999}, {"target_kind": "module"}):
            value = fixture()
            value["uses"][0]["namespaces"]["value"].update(change)
            self.refuses(value)
        for kind in ("absent", "unknown"):
            value = fixture()
            value["uses"][0]["namespaces"]["macro"] = resolution(kind, 0)
            self.refuses(value)
        for value in (None, {}, {"type": resolution()}, {"type": resolution(), "value": resolution(), "macro": None}):
            changed = fixture()
            changed["uses"][0]["namespaces"] = value
            self.refuses(changed)
        for kind in ("static", "macro", "test_binder_constraints", "constructor", "impl"):
            value = fixture()
            value["uses"][0]["namespaces"]["type"]["target_kind"] = kind
            self.check(value)

    def test_exact_context_alias_shapes_nested_context_and_inventory_refusals(self):
        value = fixture()
        for key in value.keys() - {"uses", "extern_projection"}:
            self.refuses(value | {key: "unsupported"})
        for key in value:
            changed = copy.deepcopy(value)
            del changed[key]
            self.refuses(changed)
        self.refuses(value | {"approved": True})
        for profile in (None, [], "future"):
            self.refuses(profile=profile)
        self.refuses(value | {"extern_projection": None})
        for change in ({"kind": "future"}, {"alias": None}, {"alias": "λ"}, {"alias": "\ud800"}, {"alias": "a" * 129},
                       {"kind": "glob"}, {"extra": True}):
            changed = fixture()
            changed["uses"][0].update(change)
            self.refuses(changed)
        self.refuses(fixture() | {"extern_projection": data.fixture("core-alloc-v1")})

    def test_malformed_numeric_noncanonical_and_global_budget_refusals(self):
        payload = data.encode(fixture())
        for invalid in (None, "text", bytearray(payload), b"", b"\xff", payload[:-1], payload + b"\n",
                        b"[" * 17 + b"0" + b"]" * 17, b'{"a":1,"a":2}', b'{"n":NaN}',
                        payload.replace(b'"definition":5', b'"definition":5.0', 1),
                        payload.replace(b'"benign"', b'"\\u0062enign"', 1), b"x" * (512 * 1024 + 1)):
            with self.assertRaises(uses.UseProjectionError):
                uses.decode_use_projection(invalid, profile="fixed-fixture")


    def test_closed_byte_api_has_no_provider_or_budget_options(self):
        class Trap:
            def __len__(self):
                raise AssertionError("caller length callback")

            def __bytes__(self):
                raise AssertionError("caller bytes callback")

        raw = data.encode(fixture())
        for value in (Trap(), memoryview(raw), True):
            with self.assertRaisesRegex(uses.UseProjectionError, "^use projection JSON is unsupported$"):
                uses.decode_use_projection(value, profile="fixed-fixture")
        for key in ("provider", "backend", "parser", "source", "environment", "allowlist", "max_bytes"):
            with self.assertRaises(TypeError):
                uses.decode_use_projection(raw, profile="fixed-fixture", **{key: object()})


if __name__ == "__main__":
    unittest.main()
