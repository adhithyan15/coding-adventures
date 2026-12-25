"""Module/reexport identities preserve missing tables and ambiguous data."""

import copy
import dataclasses
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_use_projection as data
import ver35_module_projection as modules


def child(name="benign", namespace="value", resolution=None):
    return {"name": name, "namespace": namespace,
            "resolution": data.resolution("local", 0, 6, "function") if resolution is None else resolution,
            "visibility": {"kind": "restricted", "module": {"crate": 0, "definition": 0}}, "reexports": []}


def fixture(profile="fixed-fixture"):
    nested = data.fixture(profile)
    binding = child()
    binding["reexports"] = [{"kind": "single", "target": data.resolution("local", 0, 5, "use")},
                            {"kind": "glob", "target": data.resolution("external", 1, 20, "use")},
                            {"kind": "extern-crate", "target": data.resolution("local", 0, 1, "extern_crate")},
                            {"kind": "macro-use", "target": None}, {"kind": "macro-export", "target": None}]
    return modules.CONTEXT | {"profile": profile, "crate_name": nested["crate_name"], "use_projection": nested,
        "modules": [{"definition": 0, "children_present": True, "ambiguities_present": True,
                     "children": [binding], "ambiguities": [{"main": child("first", "type", data.resolution("unknown")),
                         "second": child("second", "macro", data.resolution("external", 1, 21, "macro"))}]}]}


class ModuleProjectionTests(unittest.TestCase):
    def check(self, value=None, profile="fixed-fixture"):
        return modules.decode_module_projection(data.data.encode(fixture(profile) if value is None else value), profile=profile)

    def refuses(self, value=None, **kwargs):
        with self.assertRaises(modules.ModuleProjectionError) as error:
            self.check(value, **kwargs)
        self.assertNotIn("benign", str(error.exception))

    def test_both_profiles_preserve_private_reexports_unknowns_and_ambiguity_roles(self):
        for profile in ("fixed-fixture", "core-alloc-v1"):
            value = fixture(profile)
            before = copy.deepcopy(value)
            result = self.check(value, profile)
            self.assertEqual(before, value)
            binding = result.modules[0].children[0]
            self.assertEqual(binding.resolution.definition, 6)
            self.assertEqual(binding.visibility.module_definition, 0)
            self.assertEqual([row.kind for row in binding.reexports], ["single", "glob", "extern-crate", "macro-use", "macro-export"])
            self.assertEqual(result.modules[0].ambiguities[0].main.name, "first")
            self.assertEqual(result.modules[0].ambiguities[0].second.namespace, "macro")
            summary = result.describe()
            self.assertEqual(summary["binding_count"], 3)
            self.assertEqual(summary["ambiguity_count"], 1)
            self.assertEqual(summary["unknown_resolution_count"], 1)
            self.assertEqual(summary["reexport_count"], 5)
            self.assertEqual(summary["capability_verdict"], "not-evaluated")
            self.assertNotIn("benign", str(summary))
            with self.assertRaises(dataclasses.FrozenInstanceError):
                binding.name = "std"
            with self.assertRaises(dataclasses.FrozenInstanceError):
                binding.visibility.kind = "public"

    def test_missing_tables_empty_invented_data_and_complete_ordered_module_coverage(self):
        value = fixture()
        row = value["modules"][0]
        row.update(children_present=False, ambiguities_present=False, children=[], ambiguities=[])
        description = self.check(value).describe()
        self.assertEqual(description["missing_children_table_count"], 1)
        self.assertEqual(description["missing_ambiguity_table_count"], 1)
        self.assertEqual(description["table_coverage"], "data-only")
        inventory = value["use_projection"]["extern_projection"]["inventory"]["definitions"]
        inventory.append({"index": 7, "kind": "module", "parent": 0, "payload": {}})
        self.refuses(value)
        value["modules"].append(copy.deepcopy(row) | {"definition": 7})
        self.assertEqual(self.check(value).describe()["module_count"], 2)
        self.refuses(value | {"modules": value["modules"][::-1]})
        self.refuses(value | {"modules": [row, row]})
        for key, bad in (("children", [child()]), ("ambiguities", fixture()["modules"][0]["ambiguities"])):
            changed = copy.deepcopy(value)
            changed["modules"][0][key] = bad
            self.refuses(changed)
        for rows in (None, {}, [], [None]):
            self.refuses(value | {"modules": rows})
        for bad in (True, -1, 6, 999):
            changed = fixture()
            changed["modules"][0]["definition"] = bad
            self.refuses(changed)

    def test_namespace_mapping_and_target_references_do_not_follow_names(self):
        for namespace, kinds in (("type", ("module", "struct", "trait", "type_alias", "type_parameter", "enum", "variant")),
                                 ("value", ("function", "const", "static", "constructor", "associated_function")),
                                 ("macro", ("macro",)), ("unknown", ("impl", "use", "extern_crate", "test_binder_constraints"))):
            for kind in kinds:
                value = fixture()
                value["modules"][0]["children"] = [child("std", namespace, data.resolution("external", 1, 999, kind))]
                self.check(value)
                value["modules"][0]["children"][0]["namespace"] = "macro" if namespace != "macro" else "type"
                self.refuses(value)
        for namespace in ("type", "value", "macro", "unknown"):
            value = fixture()
            value["modules"][0]["children"] = [child(namespace=namespace, resolution=data.resolution("unknown"))]
            self.assertGreaterEqual(self.check(value).describe()["unknown_resolution_count"], 1)
        for resolution in (data.resolution(), data.resolution("external", 999, 1, "module"),
                           data.resolution("local", 0, 6, "const"), data.resolution("unknown", 0),
                           data.resolution("external", 1, True, "module"), None):
            value = fixture()
            value["modules"][0]["children"][0]["resolution"] = resolution
            self.refuses(value)

    def test_visibility_reexport_chain_and_ambiguity_identity_are_independently_checked(self):
        for visibility in ({"kind": "public", "module": None}, {"kind": "restricted", "module": {"crate": 1, "definition": 999}}):
            value = fixture()
            value["modules"][0]["children"][0]["visibility"] = visibility
            self.check(value)
        for visibility in (None, {}, {"kind": "public", "module": {}}, {"kind": "future", "module": None},
                           {"kind": "restricted", "module": None}, {"kind": "restricted", "module": {"crate": 0, "definition": 6}},
                           {"kind": "restricted", "module": {"crate": 999, "definition": 0}},
                           {"kind": "restricted", "module": {"crate": True, "definition": 0}}):
            value = fixture()
            value["modules"][0]["children"][0]["visibility"] = visibility
            self.refuses(value)
        for chain in (None, {}, [None], [{"kind": "future", "target": None}], [{"kind": "single", "target": None}],
                      [{"kind": "glob", "target": data.resolution("unknown")}],
                      [{"kind": "single", "target": data.resolution("local", 0, 6, "function")}],
                      [{"kind": "macro-use", "target": data.resolution("local", 0, 5, "use")}],
                      [{"kind": "macro-export", "target": None}] * 17):
            value = fixture()
            value["modules"][0]["children"][0]["reexports"] = chain
            self.refuses(value)
        for pairs in (None, {}, [None], [{"main": child(), "second": child()}],
                      fixture()["modules"][0]["ambiguities"] * 2):
            value = fixture()
            value["modules"][0]["ambiguities"] = pairs
            self.refuses(value)

    def test_exact_schema_types_identifiers_context_canonical_order_and_global_budgets(self):
        value = fixture()
        for key in value.keys() - {"modules", "use_projection"}:
            self.refuses(value | {key: "future"})
        for profile in (None, [], "future"):
            self.refuses(profile=profile)
        self.refuses(value | {"use_projection": None})
        self.refuses(value | {"use_projection": data.fixture("core-alloc-v1")})
        for change in ({"name": "λ"}, {"name": "x" * 129}, {"name": None}, {"name": ""},
                       {"namespace": []}, {"namespace": "future"}, {"extra": True}):
            changed = fixture()
            changed["modules"][0]["children"][0].update(change)
            self.refuses(changed)
        for change in ({"children_present": 1}, {"ambiguities_present": None}, {"extra": True}, {"children": None}):
            changed = fixture()
            changed["modules"][0].update(change)
            self.refuses(changed)
        first, second = child("a"), child("b")
        self.refuses(value | {"modules": [value["modules"][0] | {"children": [second, first]}]})
        self.refuses(value | {"modules": [value["modules"][0] | {"children": [first, first]}]})
        for count in (1024, 1025):
            changed = fixture()
            changed["modules"][0].update(ambiguities=[], children=sorted([child(f"binding_{index}") for index in range(count)], key=data.data.encode))
            if count == 1024:
                self.assertEqual(self.check(changed).describe()["binding_count"], count)
            else:
                self.refuses(changed)
        changed = fixture()
        changed["modules"][0]["ambiguities"] = sorted([
            {"main": child(f"a_{index}"), "second": child(f"b_{index}")} for index in range(129)], key=data.data.encode)
        self.refuses(changed)
        self.refuses(value | {"modules": value["modules"] * 257})
        changed = fixture()
        changed["use_projection"]["extern_projection"]["inventory"]["definitions"].append(
            {"index": 7, "kind": "module", "parent": 0, "payload": {}})
        root = changed["modules"][0]
        root.update(children=sorted([child(f"binding_{index}") for index in range(1024)], key=data.data.encode), ambiguities=[])
        changed["modules"].append(copy.deepcopy(root) | {"definition": 7, "children": [child()]})
        self.refuses(changed)
        for row in changed["modules"]:
            row.update(children=[], ambiguities=sorted([
                {"main": child(f"a_{index}"), "second": child(f"b_{index}")} for index in range(65)], key=data.data.encode))
        self.refuses(changed)
        payload = data.data.encode(value)
        for bad in (None, "text", bytearray(payload), b"", b"\xff", payload[:-1], payload + b"\n",
                    payload.replace(b'"benign"', b'"\\u0062enign"'), b'{"n":NaN}', b'{"n":1,"n":2}',
                    b"[" * 17 + b"0" + b"]" * 17, b"x" * (512 * 1024 + 1)):
            with self.assertRaises(modules.ModuleProjectionError):
                modules.decode_module_projection(bad, profile="fixed-fixture")


    def test_closed_byte_api_has_no_provider_or_budget_options(self):
        class Trap:
            def __len__(self):
                raise AssertionError("caller length callback")

            def __bytes__(self):
                raise AssertionError("caller bytes callback")

        raw = data.data.encode(fixture())
        for value in (Trap(), memoryview(raw), True):
            with self.assertRaisesRegex(modules.ModuleProjectionError, "^module projection JSON is unsupported$"):
                modules.decode_module_projection(value, profile="fixed-fixture")
        for key in ("provider", "backend", "parser", "source", "environment", "allowlist", "max_bytes"):
            with self.assertRaises(TypeError):
                modules.decode_module_projection(raw, profile="fixed-fixture", **{key: object()})


if __name__ == "__main__":
    unittest.main()
