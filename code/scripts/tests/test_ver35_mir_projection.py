"""Typed MIR structure cannot certify effects, dispatch or producer honesty."""

from __future__ import annotations

import copy
import json
import sys
import unittest
from dataclasses import FrozenInstanceError
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_definitions as definitions
import ver35_mir_projection as mir


def encode(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":")).encode() + b"\n"


def fixture():
    rows = [{"index": 0, "kind": "module", "parent": None, "payload": {}}]
    for kind, payload in [("function", {}), ("associated_function", {}), ("function", {}),
                          ("constructor", {"form": "function", "owner": "struct"}), ("field", {}), ("closure", {})]:
        rows.append({"index": len(rows), "kind": kind, "parent": 0, "payload": payload})
    inventory = definitions.CONTEXT | {"crate_name": "ver35_definition_fixture", "definitions": rows}
    callee = {"kind": "definition", "crate": 0, "index": 1, "generic_arguments": "not-projected", "instance": "not-resolved"}
    blocks = []
    for kind, successors in [("goto", [1]), ("switch-int", [2, 2]), ("unwind-resume", []), ("unwind-terminate", []),
                             ("return", []), ("unreachable", []), ("drop", [0]), ("call", [0]), ("tail-call", []), ("assert", [0])]:
        operand = (callee if kind == "call" else callee | {"crate": 2, "index": 42} if kind == "tail-call" else None)
        blocks.append({"index": len(blocks), "statement_count": 1, "terminator": kind, "successors": successors, "callee": operand})
    return mir.CONTEXT | {"crate_name": "ver35_definition_fixture", "inventory": inventory,
                          "external_crates": [{"index": 2, "stable_crate_id": "0123456789abcdef"},
                                              {"index": 3, "stable_crate_id": "fedcba9876543210"}],
                          "bodies": [{"owner": 1, "blocks": blocks}, {"owner": 2, "blocks": [
                              {"index": 0, "statement_count": 0, "terminator": "tail-call", "successors": [],
                               "callee": callee | {"crate": 3, "index": 1}}]}],
                          "unavailable_functions": [3], "unprojected_mir_keys": [4, 6]}


def return_block(index, count=0):
    return {"index": index, "statement_count": count, "terminator": "return", "successors": [], "callee": None}


def minimal(profile="fixed-fixture"):
    value = fixture()
    crate = {"fixed-fixture": "ver35_definition_fixture", "installed-codec": "wasm_leb128"}[profile]
    value["crate_name"] = value["inventory"]["crate_name"] = crate
    value["external_crates"] = []
    value["bodies"] = [{"owner": 1, "blocks": [return_block(0)]}, {"owner": 2, "blocks": [return_block(0)]}]
    return value


class ProjectionTests(unittest.TestCase):
    def setUp(self):
        self.value = fixture()
        self.payload = encode(self.value)

    def capture(self, value=None, *, payload=None, profile="fixed-fixture"):
        return mir.decode_projection(self.payload if payload is None and value is None else encode(value) if payload is None else payload,
                                     profile=profile)

    def refuse(self, value):
        with self.assertRaises(mir.ProjectionError):
            self.capture(value)

    def test_all_terminators_operands_and_retained_data_are_structural_only(self):
        result = self.capture()
        self.assertEqual(result.canonical, self.payload)
        self.assertEqual(result.bodies[0].blocks[1].successors, (2, 2))
        self.assertEqual(result.unavailable_functions, (3,))
        self.assertEqual(result.unprojected_mir_keys, (4, 6))
        self.assertEqual(result.describe()["body_count"], 2)
        self.assertEqual(result.describe()["block_count"], 11)
        self.assertEqual(result.describe()["scope"], "structural-data-only")
        self.assertEqual(result.describe()["capability_verdict"], "not-evaluated")
        with self.assertRaises(FrozenInstanceError):
            result.bodies[0].owner = 0
        value = copy.deepcopy(self.value)
        value["bodies"][0]["blocks"][7]["callee"] = {"kind": "function-pointer", "instance": "not-resolved"}
        self.assertEqual(self.capture(value).describe()["unresolved_function_pointers"], 1)
        for index in (2, 4):
            value = copy.deepcopy(self.value)
            value["bodies"][0]["blocks"][7]["callee"]["index"] = index
            self.capture(value)

    def test_outer_nested_context_schema_states_and_keys_cannot_upgrade(self):
        for key in mir.CONTEXT:
            value = copy.deepcopy(self.value)
            value[key] = "publishable"
            self.refuse(value)
        for value in ([], self.value | {"extra": True}, {k: v for k, v in self.value.items() if k != "bodies"},
                      self.value | {"crate_name": "wasm_leb128"}, self.value | {"inventory": {}}, self.value | {"inventory": []}):
            self.refuse(value)
        value = copy.deepcopy(self.value)
        value["inventory"]["crate_name"] = "wasm_leb128"
        self.refuse(value)
        value["crate_name"] = "wasm_leb128"
        self.capture(value, profile="installed-codec")
        for profile in (None, True, "unknown"):
            with self.assertRaises(mir.ProjectionError):
                self.capture(profile=profile)

    def test_functions_cannot_disappear_duplicate_or_move_to_nonfunction_keys(self):
        changes = [self.value | {"bodies": []}, self.value | {"unavailable_functions": []},
                   self.value | {"unavailable_functions": [1, 3]}, self.value | {"unavailable_functions": [3, 3]},
                   self.value | {"unprojected_mir_keys": [1]}, self.value | {"unprojected_mir_keys": [6, 4]},
                   self.value | {"unprojected_mir_keys": [4, 4]}, self.value | {"unprojected_mir_keys": [100]}]
        for owner in (0, True, -1, 99, 3):
            value = copy.deepcopy(self.value)
            value["bodies"][1]["owner"] = owner
            changes.append(value)
        value = copy.deepcopy(self.value)
        value["bodies"].reverse()
        changes.append(value)
        for value in changes:
            self.refuse(value)
        for field in ("bodies", "unavailable_functions", "unprojected_mir_keys"):
            self.refuse(self.value | {field: {}})

    def test_blocks_exact_types_targets_successor_cardinality_and_unsupported_forms(self):
        for update in ({"index": True}, {"index": 1}, {"statement_count": -1}, {"statement_count": True},
                       {"statement_count": 65537}, {"successors": [99]}, {"successors": [False]}, {"successors": {}},
                       {"successors": []}, {"terminator": "inline-asm"}, {"terminator": {}}, {"callee": {}}, {"extra": 0}):
            value = copy.deepcopy(self.value)
            value["bodies"][0]["blocks"][0].update(update)
            self.refuse(value)
        for block in ({}, None):
            value = copy.deepcopy(self.value)
            value["bodies"][0]["blocks"][0] = block
            self.refuse(value)
        for body in ({"owner": 1, "blocks": []}, {"owner": 1, "blocks": {}}, {"owner": 1}, []):
            value = copy.deepcopy(self.value)
            value["bodies"][0] = body
            self.refuse(value)

    def test_callee_local_external_linkage_and_unknown_claims_refuse(self):
        for update in ({"kind": "safe"}, {"crate": True}, {"crate": -1}, {"crate": 2**32}, {"index": 2**32},
                       {"index": 0}, {"index": 5}, {"index": 99}, {"instance": "resolved"}, {"generic_arguments": []}, {"extra": 0}):
            value = copy.deepcopy(self.value)
            value["bodies"][0]["blocks"][7]["callee"].update(update)
            self.refuse(value)
        for operand in (None, [], {"kind": "function-pointer", "instance": "resolved"},
                        {"kind": "function-pointer", "instance": "not-resolved", "address": 1}):
            value = copy.deepcopy(self.value)
            value["bodies"][0]["blocks"][7]["callee"] = operand
            self.refuse(value)
        for table in ([], {}, [{}], [{"index": 0, "stable_crate_id": "0" * 16}],
                      [{"index": 2, "stable_crate_id": "A" * 16}], [{"index": 2, "stable_crate_id": True}],
                      self.value["external_crates"] * 2, self.value["external_crates"] + [{"index": 3, "stable_crate_id": "0" * 16}]):
            self.refuse(self.value | {"external_crates": table})

    def test_aggregate_json_canonical_and_resource_budgets_refuse(self):
        self.assertEqual((mir.MAX_BYTES, mir.MAX_DEPTH, mir.MAX_NODES), (512*1024, 12, 100000))
        depth = b"["*12+b"0"+b"]"*12
        nodes = b"["+b",".join([b"0"]*100000)+b"]"
        for at_cap, over in ((depth, b"["+depth+b"]"), (nodes, nodes[:-1]+b",0]")):
            self.assertLess(len(over), 512*1024)
            with self.assertRaisesRegex(mir.ProjectionError, "^typed MIR fields are unsupported$"):
                self.capture(payload=at_cap)
            with self.assertRaisesRegex(mir.ProjectionError, "^typed MIR JSON refused$"):
                self.capture(payload=over)
        padded = self.payload[:-1]+b" "*(512*1024-len(self.payload))+b"\n"
        self.assertEqual(len(padded), 512*1024)
        with self.assertRaisesRegex(mir.ProjectionError, "^typed MIR encoding is noncanonical$"):
            self.capture(payload=padded)
        with self.assertRaisesRegex(mir.ProjectionError, "^typed MIR JSON refused$"):
            self.capture(payload=padded+b" ")
        for payload in (b"", b"\xff", b"[" * 13 + b"]" * 13, b'{"x":NaN}', b'{"x":1.0}', b'{"x":1e2}',
                        b" " + self.payload, self.payload[:-1], self.payload + b"\n", bytearray(self.payload),
                        self.payload.replace(b'"bodies":', b'"bodies":[],"bodies":', 1)):
            with self.assertRaises(mir.ProjectionError):
                self.capture(payload=payload)

    def test_actual_per_body_aggregate_blocks_and_reported_statement_counts(self):
        self.assertEqual((mir.MAX_BLOCKS, mir.MAX_STATEMENTS), (2048, 65536))
        for profile in ("fixed-fixture", "installed-codec"):
            value = minimal(profile)
            value["bodies"] = [{"owner": 1, "blocks": [return_block(index) for index in range(2048)]}]
            value["unavailable_functions"] = [2, 3]
            self.assertLess(len(encode(value)), 512*1024)
            result = self.capture(value, profile=profile)
            self.assertEqual(result.describe()["block_count"], 2048)
            self.assertEqual(result.unavailable_functions, (2, 3))
            value["bodies"][0]["blocks"].append(return_block(2048))
            self.assertLess(len(encode(value)), 512*1024)
            with self.assertRaisesRegex(mir.ProjectionError, "^typed MIR block count is unsupported$"):
                self.capture(value, profile=profile)
            value = minimal(profile)
            for body in value["bodies"]:
                body["blocks"] = [return_block(index) for index in range(1024)]
            self.assertEqual(self.capture(value, profile=profile).describe()["block_count"], 2048)
            value["bodies"][0]["blocks"].append(return_block(1024))
            self.assertLess(len(encode(value)), 512*1024)
            with self.assertRaisesRegex(mir.ProjectionError, "^typed MIR aggregate budget exceeded$"):
                self.capture(value, profile=profile)
            # These are reported counts, NOT projected statement/effect rows.
            value = minimal(profile)
            value["bodies"][0]["blocks"][0]["statement_count"] = 65536
            result = self.capture(value, profile=profile)
            self.assertEqual(result.bodies[0].blocks[0].statement_count, 65536)
            self.assertEqual(result.describe()["eligibility"], "not-evaluated")
            value["bodies"][0]["blocks"][0]["statement_count"] = 65537
            with self.assertRaisesRegex(mir.ProjectionError, "^typed MIR integer is unsupported$"):
                self.capture(value, profile=profile)
            for body in value["bodies"]:
                body["blocks"][0]["statement_count"] = 32768
            self.assertEqual(sum(body.blocks[0].statement_count for body in self.capture(value, profile=profile).bodies), 65536)
            value["bodies"][1]["blocks"][0]["statement_count"] += 1
            with self.assertRaisesRegex(mir.ProjectionError, "^typed MIR aggregate budget exceeded$"):
                self.capture(value, profile=profile)

    def test_actual_external_crate_cap_has_complete_typed_reference_premises(self):
        self.assertEqual(mir.MAX_EXTERNAL_CRATES, 1024)
        for profile in ("fixed-fixture", "installed-codec"):
            value = minimal(profile)
            value["bodies"] = [{"owner": 1, "blocks": []}]
            value["unavailable_functions"] = [2, 3]
            for count in (1024, 1025):
                value["external_crates"] = [{"index": index, "stable_crate_id": f"{index:016x}"} for index in range(1, count+1)]
                value["bodies"][0]["blocks"] = [
                    {"index": index-1, "statement_count": 0, "terminator": "tail-call", "successors": [],
                     "callee": {"kind": "definition", "crate": index, "index": 42,
                                "generic_arguments": "not-projected", "instance": "not-resolved"}}
                    for index in range(1, count+1)]
                self.assertLess(len(encode(value)), 512*1024)
                if count == 1024:
                    result = self.capture(value, profile=profile)
                    self.assertEqual(tuple(row.index for row in result.external_crates), tuple(range(1, 1025)))
                    self.assertEqual(tuple(block.callee.crate for block in result.bodies[0].blocks), tuple(range(1, 1025)))
                    self.assertEqual(result.describe()["external_crate_count"], 1024)
                else:
                    with self.assertRaisesRegex(mir.ProjectionError, "^typed MIR external crate count is unsupported$"):
                        self.capture(value, profile=profile)

    def test_fabricated_empty_projection_stays_unqualified_and_api_closed(self):
        value = copy.deepcopy(self.value)
        value["inventory"]["definitions"] = value["inventory"]["definitions"][:1]
        for key in ("bodies", "external_crates", "unavailable_functions", "unprojected_mir_keys"):
            value[key] = []
        result = self.capture(value)
        self.assertEqual(result.describe()["body_count"], 0)
        self.assertEqual(result.describe()["semantic_completeness"], "not-established")
        self.assertEqual(result.describe()["eligibility"], "not-evaluated")
        class Trap:
            def __len__(self):
                raise AssertionError("caller length callback")

            def __bytes__(self):
                raise AssertionError("caller bytes callback")

        for raw in (Trap(), memoryview(self.payload), True):
            with self.assertRaisesRegex(mir.ProjectionError, "^typed MIR JSON refused$"):
                mir.decode_projection(raw, profile="fixed-fixture")
        for key in ("provider", "backend", "parser", "source", "environment", "max_bytes", "max_blocks", "metadata_override"):
            with self.assertRaises(TypeError):
                mir.decode_projection(self.payload, profile="fixed-fixture", **{key: object()})


if __name__ == "__main__":
    unittest.main()
