"""Alias spelling cannot replace resolved identity; fabricated data grants nothing."""

from __future__ import annotations

import copy
import sys
import unittest
from dataclasses import FrozenInstanceError
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_definitions as fixtures
import ver35_extern_projection as imports


def encode(value):
    return fixtures.canonical(value)


def fixture(profile="fixed-fixture"):
    inventory = fixtures.fixture()
    crate = "ver35_definition_fixture" if profile == "fixed-fixture" else "wasm_leb128"
    inventory["crate_name"] = crate
    inventory["definitions"] = inventory["definitions"][:1]
    for kind in ("extern_crate", "extern_crate", "extern_crate", "extern_crate", "use", "function"):
        inventory["definitions"].append({"index": len(inventory["definitions"]), "kind": kind, "parent": 0, "payload": {}})
    context = {key: value for key, value in inventory.items() if key not in {"schema", "scope", "definitions"}}
    return context | {"schema": "ver35-resolved-extern-crates-v1", "scope": "resolved-local-extern-crate-declarations",
                      "snapshot": "after-analysis", "optimization": "opt-level-0", "panic": "abort", "profile": profile,
                      "inventory": inventory, "external_crates": [
                          {"index": 1, "name": "core", "stable_crate_id": "1" * 16},
                          {"index": 2, "name": "std", "stable_crate_id": "2" * 16},
                          {"index": 3, "name": "alloc", "stable_crate_id": "3" * 16}],
                      "bindings": [
                          {"definition": 1, "kind": "external", "declared_name": "std", "alias": "harmless", "crate": 2},
                          {"definition": 2, "kind": "local-self", "declared_name": "self", "alias": "std", "crate": 0},
                          {"definition": 3, "kind": "unresolved", "declared_name": "alloc", "alias": "_", "crate": None},
                          {"definition": 4, "kind": "external", "declared_name": "core", "alias": "core", "crate": 1}]}


def population(count, profile="fixed-fixture"):
    value = fixture(profile)
    value["inventory"]["definitions"] = value["inventory"]["definitions"][:1]+[
        {"index": index, "kind": "extern_crate", "parent": 0, "payload": {}}
        for index in range(1, count+1)]
    value["external_crates"] = value["external_crates"][:1]
    value["bindings"] = [{"definition": index, "kind": "external", "declared_name": "a", "alias": "a", "crate": 1}
                         for index in range(1, count+1)]
    return value


class ExternTests(unittest.TestCase):
    def setUp(self):
        self.value = fixture()

    def check(self, value=None, profile="fixed-fixture"):
        return imports.decode_extern_projection(encode(self.value if value is None else value), profile=profile)

    def test_aliases_unknowns_self_and_unbound_loaded_crates_remain_distinct(self):
        for profile in ("fixed-fixture", "core-alloc-v1"):
            value = fixture(profile)
            before = copy.deepcopy(value)
            result = self.check(value, profile)
            self.assertEqual(value, before)
            self.assertEqual(result.bindings[0].alias, "harmless")
            self.assertEqual(result.crates[1].name, "std")
            self.assertEqual(result.bindings[1].kind, "local-self")
            summary = result.describe()
            for name, count in {"resolved_std_binding_count": 1, "loaded_std_crate_count": 1,
                                "unresolved_import_count": 1, "local_self_count": 1, "unbound_external_crate_count": 1,
                                "unprojected_use_count": 1}.items():
                self.assertEqual(summary[name], count)
            self.assertEqual(summary["eligibility"], "not-evaluated")
            self.assertEqual(summary["producer_origin"], "not-authenticated")
            self.assertEqual(summary["source_binding"], "not-established")
            with self.assertRaises(FrozenInstanceError):
                result.bindings[0].alias = "hidden"
            with self.assertRaises(FrozenInstanceError):
                result.crates[0].name = "changed"
            with self.assertRaises(FrozenInstanceError):
                result.canonical = b"changed"
        self.value["bindings"][0].update({"declared_name": "core", "alias": "pure"})
        self.assertEqual(self.check().describe()["resolved_std_binding_count"], 1)
        self.value["bindings"][0].update({"crate": 1, "alias": "std"})
        summary = self.check().describe()
        self.assertEqual(summary["resolved_std_binding_count"], 0)
        self.assertEqual(summary["loaded_std_crate_count"], 1)

    def test_empty_invented_projection_and_equal_names_cannot_mint_a_capability_verdict(self):
        value = copy.deepcopy(self.value)
        value["inventory"]["definitions"] = value["inventory"]["definitions"][:1]
        value["bindings"] = []
        value["external_crates"] = []
        summary = self.check(value).describe()
        self.assertEqual(summary["resolved_std_binding_count"], 0)
        self.assertEqual(summary["capability_verdict"], "not-evaluated")
        self.assertEqual(summary["dependency_completeness"], "not-established")
        self.value["external_crates"][2]["name"] = "core"
        self.assertEqual(len(self.check().crates), 3)
        self.value["bindings"][0]["alias"] = "_" * 128
        self.check()

    def test_fixed_context_and_nested_inventory_cannot_be_renamed_or_upgraded(self):
        for key in self.value.keys() - {"inventory", "external_crates", "bindings"}:
            for replacement in (None, True, 1, [], {}, "unsupported"):
                value = copy.deepcopy(self.value)
                value[key] = replacement
                with self.subTest(key=key), self.assertRaises(imports.ExternError):
                    self.check(value)
        for profile in (None, 1, [], "installed-codec", "core-alloc-v1", "unsupported"):
            with self.assertRaises(imports.ExternError):
                self.check(profile=profile)
        value = copy.deepcopy(self.value)
        value["inventory"]["definitions"][1]["kind"] = "static"
        with self.assertRaises(imports.ExternError):
            self.check(value)
        for key in self.value:
            value = copy.deepcopy(self.value)
            del value[key]
            with self.assertRaises(imports.ExternError):
                self.check(value)
        with self.assertRaises(imports.ExternError):
            self.check(self.value | {"approved": True})

    def test_crate_table_bounds_names_identity_uniqueness_and_order_are_strict(self):
        for key, values in {"index": (None, True, 0, -1, 2**32), "name": (None, 0, "", "9crate", "a-b", "\u03bb", "a" * 129),
                            "stable_crate_id": (None, "A" * 16, "a" * 15)}.items():
            for replacement in values:
                value = copy.deepcopy(self.value)
                value["external_crates"][0][key] = replacement
                with self.subTest(key=key), self.assertRaises(imports.ExternError):
                    self.check(value)
        for rows in (None, {}, [None], self.value["external_crates"][::-1],
                     [self.value["external_crates"][0]] * 2,
                     [self.value["external_crates"][0] | {"hidden": True}],
                     [self.value["external_crates"][0], self.value["external_crates"][1] | {"stable_crate_id": "1" * 16}]):
            with self.assertRaises(imports.ExternError):
                self.check(self.value | {"external_crates": rows})
        value = copy.deepcopy(self.value)
        value["external_crates"] = [{"index": index, "name": "crate_" + str(index), "stable_crate_id": f"{index:016x}"}
                                    for index in range(1, 1025)]
        self.assertEqual(len(self.check(value).crates), 1024)
        value["external_crates"].append({"index": 1025, "name": "extra", "stable_crate_id": "f" * 16})
        with self.assertRaises(imports.ExternError):
            self.check(value)

    def test_every_extern_declaration_needs_exactly_one_typed_binding(self):
        for key, values in {"definition": (None, True, -1, 0, 5, 4096), "kind": (None, [], "other"),
                            "declared_name": (None, "self", "a-b", "a" * 129), "alias": (None, "", "a-b", "\u03bb"),
                            "crate": (None, True, 0, -1, 99)}.items():
            for replacement in values:
                value = copy.deepcopy(self.value)
                value["bindings"][0][key] = replacement
                with self.subTest(key=key), self.assertRaises(imports.ExternError):
                    self.check(value)
        for row, key, replacement in ((1, "declared_name", "std"), (1, "crate", False), (1, "crate", 1),
                                       (2, "crate", 1), (2, "declared_name", "self")):
            value = copy.deepcopy(self.value)
            value["bindings"][row][key] = replacement
            with self.assertRaises(imports.ExternError):
                self.check(value)
        for rows in (None, {}, [], [None], self.value["bindings"][:-1], self.value["bindings"][::-1],
                     [self.value["bindings"][0]] * 4, [self.value["bindings"][0] | {"hidden": True}]):
            with self.assertRaises(imports.ExternError):
                self.check(self.value | {"bindings": rows})
        self.assertEqual(imports.MAX_BINDINGS, 4096)
        for count, message in ((4096, "extern projection declaration coverage differs"),
                               (4097, "extern projection binding count exceeds bounds")):
            # These duplicates fit the envelope but are NOT complete contexts.
            # At-cap reaches the later coverage check; +1 hits the count guard.
            value = self.value | {"bindings": [self.value["bindings"][0]]*count}
            self.assertLess(len(encode(value)), 512*1024)
            with self.assertRaisesRegex(imports.ExternError, "^"+message+"$"):
                self.check(value)

    def test_complete_large_population_and_outer_byte_limit_have_distinct_scopes(self):
        for profile, inventory_profile in (("fixed-fixture", "fixed-fixture"), ("core-alloc-v1", "installed-codec")):
            value = population(3000, profile)
            raw = encode(value)
            self.assertLess(len(raw), 512*1024)
            nested = imports.definitions.decode_inventory(encode(value["inventory"]), profile=inventory_profile)
            self.assertEqual(len(nested.definitions), 3001)
            result = imports.decode_extern_projection(raw, profile=profile)
            self.assertEqual(tuple(row.definition for row in result.bindings), tuple(range(1, 3001)))
            self.assertEqual(result.canonical, raw)
            self.assertEqual(result.describe()["declaration_count"], 3000)
            self.assertEqual(result.describe()["eligibility"], "not-evaluated")
            # The full definition cap is a valid nested inventory. This literal
            # complete binding vector does NOT fit the OUTER transport cap.
            larger = population(4095, profile)
            nested = imports.definitions.decode_inventory(encode(larger["inventory"]), profile=inventory_profile)
            self.assertEqual(len(nested.definitions), 4096)
            self.assertGreater(len(encode(larger)), 512*1024)
            with self.assertRaisesRegex(imports.ExternError, "^extern projection JSON is unsupported$"):
                self.check(larger, profile)

    def test_closed_original_byte_api_has_no_provider_or_limit_hooks(self):
        class Trap:
            def __len__(self):
                raise AssertionError("caller length callback")

            def __bytes__(self):
                raise AssertionError("caller bytes callback")

        raw = encode(self.value)
        for value in (Trap(), memoryview(raw), True):
            with self.assertRaisesRegex(imports.ExternError, "^extern projection JSON is unsupported$"):
                imports.decode_extern_projection(value, profile="fixed-fixture")
        for key in ("provider", "backend", "parser", "source", "environment", "max_bindings", "max_bytes"):
            with self.assertRaises(TypeError):
                imports.decode_extern_projection(raw, profile="fixed-fixture", **{key: object()})

    def test_malformed_oversized_and_alternative_canonical_spellings_refuse(self):
        payload = encode(self.value)
        for value in (None, "text", bytearray(payload), b"", b"\xff", b"[]", b"{}", payload[:-1], payload + b"\n",
                      payload.replace(b":", b": ", 1), payload.replace(b'"std"', b'"\\u0073td"', 1),
                      payload.replace(b'"index":1', b'"index":1.0', 1), payload.replace(b'"index":1', b'"index":NaN', 1),
                      payload.replace(b'"index":1', b'"index":' + b"9" * 4301, 1), b'{"a":0,"a":1}',
                      b"[" * 13 + b"0" + b"]" * 13, b" " * (512 * 1024 + 1)):
            with self.subTest(value=type(value)), self.assertRaises(imports.ExternError) as error:
                imports.decode_extern_projection(value, profile="fixed-fixture")
            self.assertNotIn("harmless", str(error.exception))


if __name__ == "__main__":
    unittest.main()
