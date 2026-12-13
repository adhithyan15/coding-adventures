"""Typed MIR structure cannot certify effects, dispatch or producer honesty."""

from __future__ import annotations

import copy
import importlib.util
import json
import sys
import unittest
from dataclasses import FrozenInstanceError
from pathlib import Path
from unittest.mock import patch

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
        for field in ("MAX_BYTES", "MAX_DEPTH", "MAX_NODES", "MAX_BLOCKS", "MAX_STATEMENTS", "MAX_EXTERNAL_CRATES"):
            with patch.object(mir, field, 1), self.assertRaises(mir.ProjectionError):
                self.capture()
        for payload in (b"", b"\xff", b"[" * 13 + b"]" * 13, b'{"x":NaN}', b'{"x":1.0}', b'{"x":1e2}',
                        b" " + self.payload, self.payload[:-1], self.payload + b"\n", bytearray(self.payload),
                        self.payload.replace(b'"bodies":', b'"bodies":[],"bodies":', 1)):
            with self.assertRaises(mir.ProjectionError):
                self.capture(payload=payload)

    def test_fabricated_empty_projection_stays_unqualified_and_host_free(self):
        value = copy.deepcopy(self.value)
        value["inventory"]["definitions"] = value["inventory"]["definitions"][:1]
        for key in ("bodies", "external_crates", "unavailable_functions", "unprojected_mir_keys"):
            value[key] = []
        result = self.capture(value)
        self.assertEqual(result.describe()["body_count"], 0)
        self.assertEqual(result.describe()["semantic_completeness"], "not-established")
        name = "ver35_projection_pure_import"
        specification = importlib.util.spec_from_file_location(name, mir.__file__)
        module = importlib.util.module_from_spec(specification)
        sys.modules[name] = module
        self.addCleanup(sys.modules.pop, name, None)
        with patch("pathlib.Path.resolve", side_effect=AssertionError("no host resolve")), patch(
            "os.open", side_effect=AssertionError("no file")
        ), patch("builtins.open", side_effect=AssertionError("no file")), patch("subprocess.Popen", side_effect=AssertionError("no process")):
            specification.loader.exec_module(module)
            self.assertEqual(module.decode_projection(encode(value), profile="fixed-fixture").describe()["eligibility"], "not-evaluated")


if __name__ == "__main__":
    unittest.main()
