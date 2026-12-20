"""Shared-context consistency never authenticates invented dependency facts."""

from __future__ import annotations

import copy
import dataclasses
import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_callee_import_context as context
from test_ver35_core_import_policy import fixture as import_fixture
from test_ver35_mir_callees import fixture as callee_fixture
from test_ver35_mir_projection import encode
from ver35_core_import_policy import ImportPolicyError, check_core_imports


def fixture():
    # Construct one inert shared inventory: append the original extern rows,
    # remap only their local declaration IDs and mark the appended function
    # unavailable in MIR. No observations from live invocations are joined.
    callee, imports = callee_fixture("installed-codec"), import_fixture()
    callee["mir"]["bodies"][0]["blocks"][7]["callee"] = {"kind": "function-pointer", "instance": "not-resolved"}
    inventory = copy.deepcopy(callee["mir"]["inventory"])
    offset = len(inventory["definitions"])-1
    for original in imports["inventory"]["definitions"][1:]:
        row = copy.deepcopy(original)
        row["index"] += offset
        if row["parent"] != 0:
            row["parent"] += offset
        inventory["definitions"].append(row)
        if row["kind"] in ("function", "associated_function"):
            callee["mir"]["unavailable_functions"].append(row["index"])
    for binding in imports["bindings"]:
        binding["definition"] += offset
    imports["inventory"] = copy.deepcopy(inventory)
    callee["mir"]["inventory"] = inventory
    crates = {row["index"]: row["stable_crate_id"] for row in imports["external_crates"]}
    for row in callee["mir"]["external_crates"]:
        row["stable_crate_id"] = crates[row["index"]]
    for row in callee["definitions"]:
        row["stable_crate_id"] = crates[row["crate"]]
    return context.CONTEXT | {"callees": callee, "extern_projection": imports}


class CalleeImportContextTests(unittest.TestCase):
    def setUp(self):
        self.value = fixture()

    def check(self, value=None):
        return context.decode_context(encode(self.value if value is None else value))

    def refuse_nested_valid(self, value, message):
        context.callees.decode_callees(encode(value["callees"]), profile="installed-codec")
        context.externs.decode_extern_projection(encode(value["extern_projection"]), profile="core-alloc-v1")
        with self.assertRaisesRegex(context.CalleeContextError, message):
            self.check(value)

    def test_complete_shared_data_retains_every_nested_unknown_and_extra_loaded_crate(self):
        before = copy.deepcopy(self.value)
        result = self.check()
        self.assertEqual(self.value, before)
        self.assertEqual(result.canonical, encode(self.value))
        self.assertEqual(result.callees.mir.inventory.canonical, result.extern_projection.inventory.canonical)
        description = result.describe()
        self.assertEqual(description["loaded_unreferenced_crate_count"], 1)
        self.assertEqual(description["callees"]["external_definition_count"], 2)
        self.assertEqual(description["callees"]["unavailable_function_count"], 2)
        self.assertEqual(description["callees"]["unresolved_function_pointers"], 1)
        self.assertEqual(description["extern_projection"]["unprojected_use_count"], 1)
        self.assertEqual(description["same_execution"], "not-established")
        self.assertEqual(description["eligibility"], "not-evaluated")
        self.assertEqual(description["producer_origin"], "not-authenticated")
        self.assertEqual(description["callees"]["instance_resolution"], "not-resolved")

    def test_exact_local_inventory_equality_refuses_unexplained_late_definitions(self):
        for kind in ("module", "function"):
            value = copy.deepcopy(self.value)
            rows = value["extern_projection"]["inventory"]["definitions"]
            rows.append({"index": len(rows), "kind": kind, "parent": 0, "payload": {}})
            self.refuse_nested_valid(value, "local inventories differ")

    def test_reference_subset_requires_index_and_stable_identity_inside_combined_packet(self):
        value = copy.deepcopy(self.value)
        value["extern_projection"]["external_crates"][1]["stable_crate_id"] = "0"*16
        self.refuse_nested_valid(value, "referenced crate identities differ")
        value = copy.deepcopy(self.value)
        value["extern_projection"]["external_crates"] = [row for row in value["extern_projection"]["external_crates"] if row["index"] != 2]
        self.refuse_nested_valid(value, "referenced crate identities differ")
        value = copy.deepcopy(self.value)
        callee = value["callees"]
        for body in callee["mir"]["bodies"]:
            for block in body["blocks"]:
                if block["callee"] is not None and block["callee"].get("crate") == 2:
                    block["callee"]["crate"] = 99
        for row in callee["mir"]["external_crates"]:
            if row["index"] == 2:
                row["index"] = 99
        callee["mir"]["external_crates"].sort(key=lambda row: row["index"])
        for row in callee["definitions"]:
            if row["crate"] == 2:
                row["crate"] = 99
        callee["definitions"].sort(key=lambda row: (row["crate"], row["index"]))
        self.refuse_nested_valid(value, "referenced crate identities differ")

    def test_policy_can_only_inspect_this_retained_extern_snapshot_and_never_promote_data(self):
        result = self.check()
        self.assertEqual(check_core_imports(result.extern_projection.canonical).describe()["eligibility"], "not-evaluated")
        for alias in (False, True):
            value = copy.deepcopy(self.value)
            value["extern_projection"]["external_crates"][1]["name"] = "std"
            if alias:
                value["extern_projection"]["bindings"][0].update(crate=2, declared_name="core", alias="benign")
            result = self.check(value)
            self.assertEqual(result.describe()["extern_projection"]["loaded_std_crate_count"], 1)
            with self.assertRaises(ImportPolicyError):
                check_core_imports(result.extern_projection.canonical)
        value = copy.deepcopy(self.value)
        value["extern_projection"]["bindings"][3]["alias"] = "std"
        result = self.check(value)
        check_core_imports(result.extern_projection.canonical)
        self.assertEqual(result.describe()["extern_projection"]["local_self_count"], 1)
        value = copy.deepcopy(self.value)
        value["extern_projection"]["bindings"][2].update(kind="unresolved", crate=None)
        result = self.check(value)
        self.assertEqual(result.describe()["extern_projection"]["unresolved_import_count"], 1)
        with self.assertRaises(ImportPolicyError):
            check_core_imports(result.extern_projection.canonical)

    def test_frozen_models_and_descriptions_preserve_private_names_as_data_only(self):
        value = copy.deepcopy(self.value)
        value["extern_projection"]["bindings"][0]["alias"] = "private_marker"
        result = self.check(value)
        self.assertNotIn("private_marker", json.dumps(result.describe()))
        with self.assertRaises(dataclasses.FrozenInstanceError):
            result.canonical = b"other"
        with self.assertRaises(dataclasses.FrozenInstanceError):
            result.extern_projection.crates[0].name = "other"
        with self.assertRaises(dataclasses.FrozenInstanceError):
            result.callees.mir.bodies[0].owner = 0
        description = result.describe()
        description["callees"]["eligibility"] = "eligible"
        self.assertEqual(result.describe()["callees"]["eligibility"], "not-evaluated")

    def test_empty_invented_context_does_not_certify_same_execution_or_purity(self):
        value = copy.deepcopy(self.value)
        inventory = value["callees"]["mir"]["inventory"]
        inventory["definitions"] = inventory["definitions"][:1]
        value["extern_projection"]["inventory"] = copy.deepcopy(inventory)
        value["extern_projection"]["bindings"] = []
        value["extern_projection"]["external_crates"] = []
        value["callees"]["definitions"] = []
        value["callees"]["mir"].update(bodies=[], unavailable_functions=[], unprojected_mir_keys=[], external_crates=[])
        description = self.check(value).describe()
        self.assertEqual(description["loaded_unreferenced_crate_count"], 0)
        self.assertEqual(description["callees"]["external_definition_count"], 0)
        for name in ("same_execution", "source_binding", "metadata_binding", "effect_closure", "semantic_completeness"):
            self.assertEqual(description[name], "not-established")
        self.assertEqual(description["capability_verdict"], "not-evaluated")

    def test_outer_fields_fixed_states_and_independent_nested_profiles_are_closed(self):
        values = [[], self.value | {"extra": True}, {k: v for k, v in self.value.items() if k != "callees"}]
        for key in context.CONTEXT:
            values.append(self.value | {key: "approved"})
            values.append(self.value | {key: True})
        for side in ("callees", "extern_projection"):
            value = copy.deepcopy(self.value)
            value[side] = {}
            values.append(value)
            value = copy.deepcopy(self.value)
            value[side]["crate_name"] = "ver35_definition_fixture"
            values.append(value)
        for value in values:
            with self.subTest(kind=type(value)), self.assertRaises(context.CalleeContextError):
                self.check(value)
        with self.assertRaises(TypeError):
            context.decode_context(encode(self.value), profile="fixed-fixture")

    def test_canonical_bytes_node_depth_and_aggregate_budgets_refuse_without_input_leaks(self):
        payload = encode(self.value)
        for raw in (None, bytearray(payload), "text", b"", b"private_marker", b"\xff", payload[:-1], payload+b"\n",
                    payload.replace(b":", b": ", 1), b'{"a":0,"a":1}', b"["*19+b"0"+b"]"*19, b" "*(512*1024+1)):
            with self.subTest(kind=type(raw)), self.assertRaises(context.CalleeContextError) as error:
                context.decode_context(raw)
            self.assertNotIn("private_marker", str(error.exception))
        # Each old nested protocol admits this bounded inventory separately;
        # the new combined protocol must still enforce its aggregate byte cap.
        value = copy.deepcopy(self.value)
        rows = value["callees"]["mir"]["inventory"]["definitions"]
        while len(rows) < 4096:
            rows.append({"index": len(rows), "kind": "synthetic_coroutine_body", "parent": 0, "payload": {}})
        value["extern_projection"]["inventory"] = copy.deepcopy(value["callees"]["mir"]["inventory"])
        context.callees.decode_callees(encode(value["callees"]), profile="installed-codec")
        context.externs.decode_extern_projection(encode(value["extern_projection"]), profile="core-alloc-v1")
        self.assertGreater(len(encode(value)), context.MAX_BYTES)
        with self.assertRaises(context.CalleeContextError):
            self.check(value)
        # Literal real transport/structure boundaries. At-cap arrays reach the
        # outer schema refusal; they are not valid complete context witnesses.
        depth = b"["*18+b"0"+b"]"*18
        nodes = b"["+b",".join([b"0"]*100000)+b"]"
        self.assertEqual((context.MAX_DEPTH, context.MAX_NODES), (18, 100000))
        for at_cap, over in ((depth, b"["+depth+b"]"), (nodes, nodes[:-1]+b",0]")):
            self.assertLess(len(over), context.MAX_BYTES)
            with self.assertRaisesRegex(context.CalleeContextError, "^callee/import context fields differ$"):
                context.decode_context(at_cap)
            with self.assertRaisesRegex(context.CalleeContextError, "^callee/import context JSON refused$"):
                context.decode_context(over)
        padded = payload[:-1]+b" "*(512*1024-len(payload))+b"\n"
        self.assertEqual(len(padded), context.MAX_BYTES)
        with self.assertRaisesRegex(context.CalleeContextError, "^callee/import encoding is noncanonical$"):
            context.decode_context(padded)
        with self.assertRaisesRegex(context.CalleeContextError, "^callee/import context JSON refused$"):
            context.decode_context(padded+b" ")

    def test_closed_byte_api_has_no_provider_limits_or_input_object_callbacks(self):
        class Trap:
            def __len__(self):
                raise AssertionError("caller length callback")

            def __bytes__(self):
                raise AssertionError("caller bytes callback")

        payload = encode(self.value)
        for value in (Trap(), memoryview(payload), True):
            with self.assertRaisesRegex(context.CalleeContextError, "^callee/import context JSON refused$"):
                context.decode_context(value)
        for key in ("backend", "parser", "source", "environment", "command", "max_bytes", "max_depth", "max_nodes"):
            with self.assertRaises(TypeError):
                context.decode_context(payload, **{key: object()})


if __name__ == "__main__":
    unittest.main()
