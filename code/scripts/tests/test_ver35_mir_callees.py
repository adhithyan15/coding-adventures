"""Complete structural hashes do not resolve generic instances or effects."""

from __future__ import annotations

import copy
import dataclasses
import sys
import unittest
from pathlib import Path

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


def catalog_population(count, profile="fixed-fixture"):
    value = fixture(profile)
    nested = value["mir"]
    nested["external_crates"] = [{"index": 2, "stable_crate_id": "0123456789abcdef"}]
    nested["unavailable_functions"] = [2, 3]
    nested["bodies"] = [{"owner": 1, "blocks": [
        {"index": index-1, "statement_count": 0, "terminator": "tail-call", "successors": [],
         "callee": {"kind": "definition", "crate": 2, "index": index,
                    "generic_arguments": "not-projected", "instance": "not-resolved"}}
        for index in range(1, count+1)]}]
    # Literal structural labels only; no hash function or collision search.
    value["definitions"] = [{"crate": 2, "index": index, "definition_kind": "function",
                             "stable_crate_id": "0123456789abcdef", "local_path_hash": f"{index:016x}"}
                            for index in range(1, count+1)]
    return value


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
        self.assertEqual(callees.MAX_DEFINITIONS, 2048)
        callees.mir.decode_projection(encode(self.value["mir"]), profile="fixed-fixture")
        for count, message in ((2048, "MIR external definition coverage or order differs"),
                               (2049, "MIR external definition table exceeds bounds")):
            # Repeated pairs with distinct literal labels are NOT complete
            # valid catalogs, even though they fit the transport envelope.
            rows = [original[0] | {"local_path_hash": f"{index:016x}"} for index in range(count)]
            value = self.value | {"definitions": rows}
            self.assertLess(len(encode(value)), 512*1024)
            with self.assertRaisesRegex(callees.CalleeError, "^"+message+"$"):
                self.check(value)

    def test_large_complete_catalog_and_nested_maximum_have_distinct_scopes(self):
        for profile in ("fixed-fixture", "installed-codec"):
            value = catalog_population(1024, profile)
            self.assertLess(len(encode(value)), 512*1024)
            result = self.check(value, profile=profile)
            pairs = tuple((2, index) for index in range(1, 1025))
            self.assertEqual(tuple((row.crate, row.index) for row in result.definitions), pairs)
            self.assertEqual(tuple((block.callee.crate, block.callee.index) for block in result.mir.bodies[0].blocks), pairs)
            self.assertEqual(result.canonical, encode(value))
            self.assertEqual(result.describe()["external_definition_count"], 1024)
            self.assertEqual(result.describe()["eligibility"], "not-evaluated")
            larger = catalog_population(2048, profile)
            self.assertLess(len(encode(larger["mir"])), 512*1024)
            snapshot = callees.mir.decode_projection(encode(larger["mir"]), profile=profile)
            self.assertEqual(sum(len(body.blocks) for body in snapshot.bodies), 2048)
            self.assertGreater(len(encode(larger)), 512*1024)
            with self.assertRaisesRegex(callees.CalleeError, "^MIR external definition JSON refused$"):
                self.check(larger, profile=profile)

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
        self.assertEqual((callees.MAX_BYTES, callees.MAX_DEPTH, callees.MAX_NODES), (512*1024, 16, 100000))
        depth = b"["*16+b"0"+b"]"*16
        nodes = b"["+b",".join([b"0"]*100000)+b"]"
        for at_cap, over in ((depth, b"["+depth+b"]"), (nodes, nodes[:-1]+b",0]")):
            self.assertLess(len(over), 512*1024)
            with self.assertRaisesRegex(callees.CalleeError, "^MIR external definition fields differ$"):
                callees.decode_callees(at_cap, profile="fixed-fixture")
            with self.assertRaisesRegex(callees.CalleeError, "^MIR external definition JSON refused$"):
                callees.decode_callees(over, profile="fixed-fixture")
        padded = payload[:-1]+b" "*(512*1024-len(payload))+b"\n"
        self.assertEqual(len(padded), 512*1024)
        with self.assertRaisesRegex(callees.CalleeError, "^MIR external definition encoding is noncanonical$"):
            callees.decode_callees(padded, profile="fixed-fixture")
        with self.assertRaisesRegex(callees.CalleeError, "^MIR external definition JSON refused$"):
            callees.decode_callees(padded+b" ", profile="fixed-fixture")
        with self.assertRaises(TypeError):
            callees.decode_callees(payload, profile="fixed-fixture", metadata_override={})

    def test_closed_original_byte_api_has_no_provider_or_callback_hooks(self):
        class Trap:
            def __len__(self):
                raise AssertionError("caller length callback")

            def __bytes__(self):
                raise AssertionError("caller bytes callback")

        payload = encode(self.value)
        self.assertEqual(self.check().describe()["eligibility"], "not-evaluated")
        for raw in (Trap(), memoryview(payload), True):
            with self.assertRaisesRegex(callees.CalleeError, "^MIR external definition JSON refused$"):
                callees.decode_callees(raw, profile="fixed-fixture")
        for key in ("provider", "backend", "parser", "source", "environment", "max_bytes", "max_definitions", "metadata_override"):
            with self.assertRaises(TypeError):
                callees.decode_callees(payload, profile="fixed-fixture", **{key: object()})


if __name__ == "__main__":
    unittest.main()
