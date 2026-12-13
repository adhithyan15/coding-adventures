"""Complete structural hashes do not resolve generic instances or effects."""

from __future__ import annotations

import copy
import dataclasses
import importlib.util
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_mir_callees as callees
from test_ver35_mir_projection import encode
from test_ver35_mir_projection import fixture as mir_fixture


def fixture(profile="fixed-fixture"):
    nested = mir_fixture()
    crate = callees.definitions.PROFILES[profile]
    nested["crate_name"] = nested["inventory"]["crate_name"] = crate
    return callees.CONTEXT | {"crate_name": crate, "mir": nested, "definitions": [
        {"crate": 2, "index": 42, "definition_kind": "function", "stable_crate_id": "0123456789abcdef", "local_path_hash": "1"*16},
        {"crate": 3, "index": 1, "definition_kind": "associated_function", "stable_crate_id": "fedcba9876543210", "local_path_hash": "2"*16}]}


class MirCalleesTests(unittest.TestCase):
    def setUp(self):
        self.value = fixture()

    def check(self, value=None, *, profile="fixed-fixture"):
        return callees.decode_callees(encode(self.value if value is None else value), profile=profile)

    def refuse(self, value):
        with self.assertRaises(callees.CalleeError) as error:
            self.check(value)
        self.assertNotIn("private-marker", str(error.exception))

    def test_both_contexts_retain_frozen_complete_nested_structure_and_only_data_states(self):
        for profile in callees.definitions.PROFILES:
            value = fixture(profile)
            before = copy.deepcopy(value)
            result = self.check(value, profile=profile)
            self.assertEqual(value, before)
            self.assertEqual(result.canonical, encode(value))
            self.assertEqual(result.mir.canonical, encode(value["mir"]))
            self.assertEqual([(row.crate, row.index) for row in result.definitions], [(2, 42), (3, 1)])
            summary = result.describe()
            self.assertEqual(summary["external_definition_count"], 2)
            self.assertEqual(summary["referenced_external_call_count"], 2)
            self.assertEqual(summary["unavailable_function_count"], 1)
            self.assertEqual(summary["unprojected_mir_key_count"], 2)
            for key, expected in (("scope", "external-definition-identities-only"), ("generic_arguments", "not-projected"),
                                  ("instance_resolution", "not-resolved"), ("statement_effects", "not-analyzed"),
                                  ("metadata_binding", "not-established"), ("source_binding", "not-established"),
                                  ("producer_origin", "not-authenticated"), ("semantic_completeness", "not-established"),
                                  ("capability_verdict", "not-evaluated"), ("eligibility", "not-evaluated")):
                self.assertEqual(summary[key], expected)
            with self.assertRaises(dataclasses.FrozenInstanceError):
                result.definitions[0].local_path_hash = "f"*16
            with self.assertRaises(dataclasses.FrozenInstanceError):
                result.mir.bodies[0].owner = 0
            with self.assertRaises(dataclasses.FrozenInstanceError):
                result.canonical = b"changed"
        for kind in callees.KINDS:
            self.value["definitions"][0]["definition_kind"] = kind
            self.check()

    def test_repeated_occurrences_coalesce_only_in_catalog_and_function_pointers_stay_unknown(self):
        block = self.value["mir"]["bodies"][0]["blocks"][7]
        block["callee"] = copy.deepcopy(self.value["mir"]["bodies"][0]["blocks"][8]["callee"])
        result = self.check()
        self.assertEqual(result.describe()["referenced_external_call_count"], 3)
        self.assertEqual(len(result.definitions), 2)
        block["callee"] = {"kind": "function-pointer", "instance": "not-resolved"}
        self.assertEqual(self.check().describe()["unresolved_function_pointers"], 1)

    def test_empty_invented_catalog_and_all_zero_unknown_counts_cannot_approve(self):
        value = fixture()
        nested = value["mir"]
        nested["inventory"]["definitions"] = nested["inventory"]["definitions"][:1]
        nested.update(bodies=[], unavailable_functions=[], unprojected_mir_keys=[], external_crates=[])
        value["definitions"] = []
        summary = self.check(value).describe()
        self.assertEqual(summary["external_definition_count"], 0)
        self.assertEqual(summary["unavailable_function_count"], 0)
        self.assertEqual(summary["capability_verdict"], "not-evaluated")
        self.assertEqual(summary["eligibility"], "not-evaluated")
        self.assertEqual(summary["instance_resolution"], "not-resolved")

    def test_complete_pair_partition_rejects_missing_extra_local_duplicate_and_order(self):
        original = copy.deepcopy(self.value["definitions"])
        for rows in (None, {}, [None], [], original[:1], original[::-1], [original[0]]*2,
                     original+[original[-1] | {"index": 99, "local_path_hash": "3"*16}],
                     [original[0] | {"crate": 0}, original[1]], [original[0] | {"crate": 99}, original[1]]):
            self.refuse(self.value | {"definitions": rows})
        value = copy.deepcopy(self.value)
        value["definitions"][0]["index"] = 41
        self.refuse(value)
        with patch.object(callees, "MAX_DEFINITIONS", 2):
            self.check()
        with patch.object(callees, "MAX_DEFINITIONS", 1):
            self.refuse(self.value)

    def test_typed_callable_fields_exact_integer_and_fixed_hash_encodings(self):
        for key, values in {"crate": (None, True, -1, 2**32), "index": (None, True, -1, 2**32),
                            "definition_kind": (None, [], "private-marker", "safe", "foreign-approved"),
                            "stable_crate_id": (None, [], "A"*16, "a"*15, "f"*16),
                            "local_path_hash": (None, True, "a"*15, "A"*16, "private-marker")}.items():
            for replacement in values:
                value = copy.deepcopy(self.value)
                value["definitions"][0][key] = replacement
                with self.subTest(key=key):
                    self.refuse(value)
        for key in self.value["definitions"][0]:
            value = copy.deepcopy(self.value)
            del value["definitions"][0][key]
            self.refuse(value)
        for key in ("debug_path", "name", "approved", "safe"):
            value = copy.deepcopy(self.value)
            value["definitions"][0][key] = "private-marker"
            self.refuse(value)

    def test_structural_collision_guards_are_new_profile_only_and_cross_crate_hash_reuse_is_valid(self):
        self.value["definitions"][1]["local_path_hash"] = "1"*16
        self.check()  # same local hash, different stable crate identity
        value = copy.deepcopy(self.value)
        value["mir"]["external_crates"][1]["stable_crate_id"] = value["mir"]["external_crates"][0]["stable_crate_id"]
        value["definitions"][1]["stable_crate_id"] = value["definitions"][0]["stable_crate_id"]
        callees.mir.decode_projection(encode(value["mir"]), profile="fixed-fixture")
        self.refuse(value)
        value = copy.deepcopy(self.value)
        block = copy.deepcopy(value["mir"]["bodies"][0]["blocks"][8])
        block["index"] = 10
        block["callee"]["index"] = 43
        value["mir"]["bodies"][0]["blocks"].append(block)
        extra = value["definitions"][0] | {"index": 43}
        value["definitions"].insert(1, extra)
        self.refuse(value)
        extra["local_path_hash"] = "3"*16
        self.assertEqual(self.check(value).describe()["external_definition_count"], 3)

    def test_outer_and_nested_context_state_schema_fields_cannot_be_upgraded(self):
        for key in callees.CONTEXT.keys() | {"crate_name"}:
            for replacement in (None, True, [], {}, "private-marker"):
                value = copy.deepcopy(self.value)
                value[key] = replacement
                with self.subTest(key=key):
                    self.refuse(value)
        for profile in (None, True, [], {}, "core-alloc-v1", "unknown", "installed-codec"):
            with self.assertRaises(callees.CalleeError):
                self.check(profile=profile)
        for value in ([], self.value | {"approved": True}, self.value | {"mir": {}},
                      {key: item for key, item in self.value.items() if key != "definitions"}):
            self.refuse(value)
        value = copy.deepcopy(self.value)
        value["mir"]["crate_name"] = "wasm_leb128"
        self.refuse(value)
        value = copy.deepcopy(self.value)
        value["mir"]["unavailable_functions"] = []
        self.refuse(value)

    def test_canonical_json_byte_depth_node_budgets_and_refusal_privacy(self):
        payload = encode(self.value)
        for raw in (None, "text", bytearray(payload), b"", b"\xff", payload[:-1], payload+b"\n",
                    payload.replace(b":", b": ", 1), payload.replace(b'"crate":2', b'"crate":2.0', 1),
                    payload.replace(b'"crate":2', b'"crate":NaN', 1), b'{"a":0,"a":1}',
                    b"["*17+b"0"+b"]"*17, b" "*(512*1024+1), b"private-marker"):
            with self.assertRaises(callees.CalleeError) as error:
                callees.decode_callees(raw, profile="fixed-fixture")
            self.assertNotIn("private-marker", str(error.exception))
        for limit in ("MAX_BYTES", "MAX_DEPTH", "MAX_NODES"):
            with patch.object(callees, limit, 1):
                self.refuse(self.value)
        with self.assertRaises(TypeError):
            callees.decode_callees(payload, profile="fixed-fixture", metadata_override={})

    def test_cold_import_and_decode_need_no_host_backend(self):
        name = "ver35_mir_callees_pure_import"
        spec = importlib.util.spec_from_file_location(name, callees.__file__)
        module = importlib.util.module_from_spec(spec)
        self.addCleanup(sys.modules.pop, name, None)
        sys.modules[name] = module
        payload = encode(self.value)
        with patch("pathlib.Path.resolve", side_effect=AssertionError("no resolve")), patch(
            "os.open", side_effect=AssertionError("no file")
        ), patch("builtins.open", side_effect=AssertionError("no file")), patch("subprocess.Popen", side_effect=AssertionError("no process")):
            spec.loader.exec_module(module)
            self.assertEqual(module.decode_callees(payload, profile="fixed-fixture").describe()["eligibility"], "not-evaluated")


if __name__ == "__main__":
    unittest.main()
